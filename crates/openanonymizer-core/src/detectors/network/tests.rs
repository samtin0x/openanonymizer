//! Tests of the IP-address finder: the evidence that an address is a person's, and the infrastructure and
//! special-purpose addresses it leaves alone.

use super::*;

/// The addresses `find` reports in `s`, as (text, reason).
fn ips_in(s: &str, strict: bool) -> Vec<(String, &'static str)> {
    let t = Text::new(s);
    let cues = Cues::new(&t, (2026, 1, 15), strict);
    find(&t, &cues).into_iter().map(|m| (m.value, m.reason.as_str())).collect()
}

fn ips(s: &str) -> Vec<(String, &'static str)> {
    ips_in(s, false)
}

fn ctx(v: &str) -> Vec<(String, &'static str)> {
    vec![(v.to_owned(), "context")]
}

#[test]
fn a_personal_word_on_the_line() {
    assert_eq!(ips("Customer 81.2.69.160 reported the outage"), ctx("81.2.69.160"));
    assert_eq!(ips("Failed login from 81.2.69.160 at 09:14"), ctx("81.2.69.160"));
    assert_eq!(ips("Usuario bloqueado: 81.2.69.160"), ctx("81.2.69.160"));
    assert_eq!(ips("自宅のIPは81.2.69.160です"), ctx("81.2.69.160"));
}

#[test]
fn a_pronoun_with_an_ip_word() {
    assert_eq!(ips("my ip is 81.2.69.160"), ctx("81.2.69.160"));
    assert_eq!(ips("Please read out the IP: 81.2.69.160"), ctx("81.2.69.160"));
    assert!(ips("my 81.2.69.160").is_empty(), "a pronoun needs an IP word");
    assert!(ips("my ip is 81.2.69.160 on the firewall").is_empty(), "an infrastructure word on the line");
}

#[test]
fn the_answer_on_the_line_below_a_request() {
    assert_eq!(ips("Could you send me your public IP?\n81.2.69.160"), ctx("81.2.69.160"));
    assert!(ips("The office uplink IP\n81.2.69.160").is_empty());
}

#[test]
fn an_ip_field_in_a_personal_record() {
    assert_eq!(
        ips(r#"{"email": "ana@example.org", "reg_ip": "81.2.69.160"}"#),
        vec![("81.2.69.160".into(), "structured")]
    );
    assert_eq!(ips("name=Ana Ruiz\nsignup_ip=81.2.69.160"), vec![("81.2.69.160".into(), "structured")]);
    assert!(ips("upstream_ip=81.2.69.160").is_empty());
}

#[test]
fn an_infrastructure_name_or_key_right_before() {
    assert!(ips("user traffic goes via the gateway 81.2.69.160").is_empty());
    assert!(ips("customer.example.org. 300 IN A 81.2.69.160").is_empty(), "a DNS record");
    assert!(ips("user portal at api.example.org 81.2.69.160").is_empty(), "a hostname");
    assert!(ips("user listen_addresses = '81.2.69.160'").is_empty(), "a config key");
    assert!(ips("user dbHost: 81.2.69.160").is_empty(), "a camelCase key");
    assert_eq!(ips("user clientIp: 81.2.69.160"), ctx("81.2.69.160"), "a client key is no infrastructure");
}

#[test]
fn versions_and_networks_are_not_addresses() {
    assert!(ips("user agent Chrome 120.0.0.1 crashed").is_empty());
    assert!(ips("user agent version 81.2.69.160").is_empty());
    assert!(ips("user range 81.2.69.0/24 blocked").is_empty());
}

#[test]
fn special_purpose_ranges_are_never_masked() {
    assert!(ips("my ip is 192.168.1.20").is_empty());
    assert!(ips_in("my ip is 10.0.0.7", true).is_empty());
    assert!(ips("login from 2001:db8::1").is_empty());
}

#[test]
fn an_infrastructure_word_on_the_line_without_a_personal_one() {
    assert!(ips("ufw allow from 81.2.69.160 to any port 22").is_empty());
    assert!(ips("Login history\nPrinter at 81.2.69.160").is_empty());
}

#[test]
fn a_device_record_with_a_mac_address() {
    assert_eq!(ips("phone 3c:22:fb:91:0a:7e 81.2.69.160"), ctx("81.2.69.160"));
    assert!(ips("printer 3c:22:fb:91:0a:7e 81.2.69.160").is_empty(), "an infrastructure device");
}

#[test]
fn a_personal_heading_earlier_in_the_paragraph() {
    assert_eq!(ips("Login history\n2026-01-10 81.2.69.160 IP Lisbon"), ctx("81.2.69.160"));
    assert!(ips("Login history\n\n2026-01-10 81.2.69.160 IP Lisbon").is_empty(), "another paragraph");
}

#[test]
fn the_client_of_an_access_log_line() {
    let log = "81.2.69.160 - - [10/Jan/2026:09:14:02 +0000] \"GET /index.html HTTP/1.1\" 200 512";
    assert_eq!(ips(log), vec![("81.2.69.160".into(), "pattern")]);
}

#[test]
fn the_strict_switches_mask_a_public_address_without_infrastructure() {
    assert_eq!(ips_in("seen 81.2.69.160 twice", true), vec![("81.2.69.160".into(), "shape")]);
    assert!(ips("seen 81.2.69.160 twice").is_empty());
    assert!(ips_in("server 81.2.69.160", true).is_empty());
}

#[test]
fn ipv6_forms() {
    assert_eq!(ips("my IPv6 is 2a02:1810:4d02:5c00::1"), ctx("2a02:1810:4d02:5c00::1"));
    assert_eq!(ips("login from 2a02:1810:4d02:5c00:91:3e:7:12"), ctx("2a02:1810:4d02:5c00:91:3e:7:12"));
    assert_eq!(
        ips("login from ::ffff:81.2.69.160"),
        [ctx("::ffff:81.2.69.160"), ctx("81.2.69.160")].concat(),
        "an IPv4-mapped address and its IPv4 tail: resolve() keeps the longer"
    );
    assert_eq!(ips("login from fe80::1%eth0"), vec![], "a link-local address with a zone");
    assert!(ips("user at 10:30:45 today").is_empty(), "a time");
    assert!(ips("user ratio 1:2:3").is_empty());
}

#[test]
fn defanged_and_bounded_addresses() {
    assert_eq!(ips("user 81[.]2[.]69[.]160 again"), ctx("81[.]2[.]69[.]160"));
    assert!(ips("user 81.2.69.160.5").is_empty(), "five numbers");
    assert!(ips("user a81.2.69.160").is_empty(), "inside a word");
    assert!(ips("user 81.2.69.1600").is_empty());
}

#[test]
fn infra_key_tokens() {
    assert!(infra_key("upstream_host"));
    assert!(infra_key("dbServer"));
    assert!(infra_key("LB_VIP"));
    assert!(!infra_key("client_host"), "a personal token wins");
    assert!(!infra_key("lastLoginIp"));
    assert!(!infra_key("note"));
}

#[test]
fn plausible_v6_shapes() {
    assert!(plausible_v6("2a02:1810::1"));
    assert!(plausible_v6("1:2:3:4:5:6:7:8"));
    assert!(!plausible_v6("10:30:45"), "no :: and too few groups");
    assert!(!plausible_v6("1::2"), "short groups, fewer than four");
    assert!(plausible_v6("::ffff:81.2.69.160"));
}
