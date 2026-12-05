# Surrogates

By default OpenAnonymizer replaces each value it finds with a placeholder such as `<PHONE_1>`. A **surrogate** is a
fake value of the same type, country and layout, written in place of the real one instead. A Spanish phone number
becomes another Spanish phone number, spaced the same way.

Use surrogates when the redacted text must still read naturally, or still pass the format checks of a downstream
tool that expects a phone number or an IBAN where one was.

Surrogates are made by rules and HMAC-SHA256, never by a generative model. Types without a surrogate rule keep a
placeholder. The output is still pseudonymised personal data: read [the safety notes](security.md#surrogates) before
you release it.

## Profiles: `invalid` and `valid`

A fake value can still be someone's real one. So there are two profiles:

- **`invalid` (the default)** makes fakes that are deliberately **invalid**: a wrong check digit, a phone number
  outside the numbering plan or in a fiction range, an IP address from the documentation ranges, an e-mail domain
  on `.example`. They look right but cannot belong to a real person. Use it for data that leaves your control. This
  is by design, not a guarantee: a phone number of no known plan, or of a country the plan data covers only in part,
  gets random digits that may be in service.
- **`valid`** makes fakes that are **valid**, for tests and analytics that validate their input. A valid DNI,
  IBAN, card or phone number **may belong to a real person**, who would then appear in someone else's record. Do not
  use it for data that leaves your control.

The profiles were called `strict` and `utility` before; those names are refused with an error that names the new
one. The rename changed no surrogate: a key gives the same fakes under `invalid` as it did under `strict`.

## Example

```sh
head -c 32 /dev/urandom > key.bin    # 32 random bytes; keep the key apart from every release
printf 'Llámame al +34 612 345 678, DNI 48213067F' \
  | openanonymizer redact --replace surrogate --placeholder-key-file key.bin
# Llámame al +34 359 227 100, DNI 81847941R    invalid: outside the Spanish plan, wrong DNI letter
printf 'Llámame al +34 612 345 678, DNI 48213067F' \
  | openanonymizer redact --replace surrogate --surrogate-profile valid --placeholder-key-file key.bin
# Llámame al +34 715 010 065, DNI 30164852F    valid: a valid Spanish mobile and DNI, maybe someone's
```

The surrogates you get depend on the key.

## Per type

| type | `invalid` | `valid` | kept from the original |
|---|---|---|---|
| Checksummed person IDs (`ES_DNI`, `ES_NIE`, `NL_BSN`, `PT_NIF`, `DE_STEUER_ID`, `PL_PESEL`, `FR_NIR`, `IT_CODICE_FISCALE`, `SE_PERSONNUMMER`, `FI_HETU`, `UK_NHS`, `BR_CPF`, `CN_RIC`, `KR_RRN`, ... 45 types) | wrong check characters | valid check characters | type, layout, an NIE's class letter; embedded fields (birth date, sex, region) are random |
| `PHONE` | a number of the same length the plan does not accept; for +1, NXX-555-0100 to 0199 (the fiction range) in a random area code, which no other plan accepts | valid in the plan, same number type (mobile, fixed line, ...) | calling code or trunk prefix, length, layout, extension words and digit count (+ number type) |
| `IBAN` | random bank code, wrong mod-97 check digits | valid, national check digits included | country, length, layout |
| `CARD` | a processor's test number of the same brand and length, then a number failing Luhn | Luhn-valid, same brand | brand (or, with no known brand, the first digit), length, layout |
| `EMAIL` | local part redrawn in its style; domain of 6 to 10 random letters on `.example` | as invalid, but a free-mail provider is kept (`gmail.example`) | local-part style (+ free-mail provider) |
| `PROFILE_URL` | host `<random>.example`; handles, ids and query values redrawn | platform kept (`linkedin.example`) | scheme, platform path words, query keys (+ platform) |
| `IP_ADDRESS` | IPv4 in 192.0.2.0/24, 198.51.100.0/24 or 203.0.113.0/24 (RFC 5737); IPv6 in 2001:db8::/32 (RFC 3849) | the same | IP version |
| `MAC_ADDRESS` | locally administered unicast address | the same | layout |
| `IMEI` | random type allocation code (TAC), failing Luhn | TAC kept, passing Luhn | length, layout (+ TAC, i.e. the phone model) |
| `SECRET`, `SECRET_UNVERIFIED` | documented provider prefix (`ghp_`, `sk-proj-`, `AKIA`, ...) kept, the rest redrawn; a labelled password keeps only its length and separators | the same | provider prefix, length, separators, alphabet |
| `DATE_OF_BIRTH` | the year of birth; `90+` for an age of 90 or more | the same | year |
| `QUASI_AGE` | the ten-year band (`40-49`); `90+` from 90 | the same | band |
| `PERSON`, `ORGANIZATION`, `ADDRESS`, `SPECIAL_*`, every other type | placeholder | placeholder | nothing |

Notes:

- `*_UNVERIFIED` values (`PHONE_UNVERIFIED`, `IBAN_UNVERIFIED`, `CARD_UNVERIFIED`, `IMEI_UNVERIFIED`) already failed
  their check, so their surrogates fail it too, in both profiles. The same holds for a person ID that fails its check
  (a labelled value with a typo).
- Where no valid person ID is found within the attempt budget (IDs that encode a region table and a full birth date,
  such as `CN_RIC` or `MX_CURP`), `invalid` falls back to random characters in the layout and `valid` to a
  placeholder.
- Names and addresses keep placeholders. Special categories never get an invented fact.

## Layout

Each occurrence keeps its own separators, spacing, case and digit script (fullwidth, Arabic-Indic, ...). Zero-width
characters and look-alike letters (`O` for `0`) are not reproduced, and a value written in words gets a surrogate in
digits. A value split across two chat messages gets one surrogate.

## Consistency and keys

- Each surrogate is derived from HMAC-SHA256 of the key, profile, type and value. The same value under the same key
  and profile gets the same surrogate in every call, file and process. `invalid` and `valid` share no surrogate.
- The key is the placeholder key (`placeholder_key`, `--placeholder-key-file`). Use 32 random bytes; surrogates
  refuse a key under 16 bytes. Without a key, a random one is drawn per mapping; WebAssembly fails with
  `NoRandomError` when it has no random source.
- A key scope (`RedactorBuilder::key_scope(recipient, release)`, CLI `--release-id ID --recipient NAME`) derives a
  separate key per release and recipient, so releases cannot be joined. The bindings do not have it yet. The
  manifest records the scope: `release`, or `cross-release` for an unscoped key.
- A surrogate never equals its original, another surrogate, or any original in the same mapping. A colliding draw is
  retried up to 32 times, then a placeholder is used. Small ranges fill fast (a /24 of documentation addresses holds
  254 hosts). Only Rust can share a `Mapping` across calls; each binding call and each CLI `redact` or `messages` run
  starts a new one (CLI `json` shares one across its texts).
- The mapping turns each surrogate back into its original. Generalised values (a year, an age band) map back to
  nothing.

## Output

| output | holds originals | contents |
|---|---|---|
| `redact_text_json` | yes (`value`) | each match has `replacement` instead of `placeholder`; ends with `"surrogate_version": "v1"` |
| `redact_messages_json` | yes (`replacements`: surrogate → `{type, value}`) | findings have `replacement`; the CLI `messages` command prints it only with `--with-originals` |
| release | **no** | `{"text", "replacements": [...], "complete", "replace", "surrogate_profile", "surrogate_version"}`, offsets into the redacted text |
| mapping | yes | `{"entries": [{"type", "value", "replacement", "form"}]}`, `form` being `placeholder`, `surrogate` or `generalised` |
| manifest | **no** | engine version, options, profile, key source, scope and fingerprint (never the key), per-type counts with kept attributes |

Ship the release with its manifest. Keep the mapping and the key apart from both.

## API

| surface | surrogates | release and mapping | manifest |
|---|---|---|---|
| Rust | `RedactorBuilder::replace(Replace::Surrogate)`, `.surrogate_profile(SurrogateProfile::Valid)` | `Redactor::redact_release_json(text, &mut mapping)`, `Mapping::to_json()` | `Manifest::new(&r)` + `add` / `add_json`, `Redactor::manifest_json(results)` |
| Python | `Redactor(replace="surrogate", surrogate_profile="valid")` | `r.redact_release(text)` → `(release, mapping)` | `r.manifest(results)` |
| Node.js | `new Redactor({ replace: "surrogate", surrogateProfile: "valid" })` | `r.redactRelease(text)` → `{ release, mapping }` | `r.manifest(results)` |
| WASM | `r.setReplace("surrogate")`, `r.setSurrogateProfile("valid")` | `r.redactRelease(text)` → `{ release, mapping }` | `r.manifest(results)` |
| C | `openanonymizer_redactor_with_replace(r, OPENANONYMIZER_REPLACE_SURROGATE, OPENANONYMIZER_SURROGATE_VALID, &status)` | `openanonymizer_redact_release_json(r, text, len, &mapping, &status)` | `openanonymizer_manifest_json(r, results_array, len, &status)` |
| Go | `Options{Replace: ReplaceSurrogate, SurrogateProfile: SurrogateValid}` | `r.RedactReleaseJSON(text)` → `release, mapping, err` | `r.Manifest(results)` |
| CLI | `--replace surrogate --surrogate-profile valid` | `redact` or `json` with `--release-out FILE --mapping-out FILE` (the mapping file is readable by its owner only and must be separate) | `--manifest-out FILE` (`redact`, `json`, `messages`) |

`replace` defaults to `keyed` when a key is given, else `placeholder`; `keyed` without a key is refused. Not yet
supported: restoring a text from its mapping, reloading a mapping, and a values-free release of a chat request.
