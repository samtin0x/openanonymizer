//! Names in running text, name propagation and organisations, on synthetic texts written for these tests (no
//! evaluation text): e-mails, chat threads, tickets and letters in English, Spanish, German, French, Italian and
//! Portuguese, and the traps of each rule: given names that are words, brands, places, products, characters, and
//! places, buildings and things named after a person.
use openanonymizer_core::{Message, Redactor};

/// The `PERSON` values of `text`, in order.
fn persons(text: &str) -> Vec<String> {
    values(&Redactor::new(), text, "PERSON")
}

/// The values of `kind` that `r` finds in `text`, in order.
fn values(r: &Redactor, text: &str, kind: &str) -> Vec<String> {
    r.analyze(text).unwrap().matches.into_iter().filter(|m| m.kind == kind).map(|m| m.value).collect()
}

#[track_caller]
fn assert_persons(text: &str, want: &[&str]) {
    assert_eq!(persons(text), want, "{text:?}");
}

#[track_caller]
fn assert_no_person(text: &str) {
    let got = persons(text);
    assert!(got.is_empty(), "{text:?}: {got:?}");
}

// --- 1. Propagation: name words found once, masked wherever they occur again --------------------------------------

#[test]
fn the_parts_of_a_local_part_are_masked_in_the_text() {
    // the family name once the text writes it after the given name
    let text = "From: priya.raman@northwind.example\nSubject: invoice\n\nHi all, Priya Raman here. The invoice is \
                late: Raman will resend it; Priya is out until Monday.";
    assert_persons(text, &["Priya Raman", "Raman", "Priya"]);
    // a part the text never writes after the given name is no family name: a team, a product, a city
    for text in [
        "From: lisa.cloud@northwind.example\n\nCloud Run is down; Google Cloud is fine.",
        "From: lisa.london@northwind.example\n\nLondon is rainy, we fly to London.",
        "@max.release please tag it. Release 4.2 is out, see the Release Notes.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn plural_mailboxes_are_not_a_given_name_and_an_initial() {
    assert_no_person("Mail roses@northwind.example for the Rose Wine tasting; guys@northwind.example: Guy ropes.");
}

#[test]
fn flast_and_firstl_local_parts_need_the_name_in_the_text() {
    // "jsmith": the family name only when the text writes "J. Smith" or "John Smith"
    let text = "Reply-To: jsmith@contoso.example\n\nThanks, J. Smith\n\nPS: Smith will be back on Tuesday.";
    assert!(persons(text).contains(&"Smith".to_owned()), "{:?}", persons(text));
    assert_no_person("Reply-To: jsmith@contoso.example\n\nThe Smith chart is attached.");
    // "sarahk": a given name of the list and an initial
    let text = "sarahk@fabrikam.example wrote:\n> Sarah here, can you check the build?";
    assert_eq!(persons(text), ["Sarah"]);
}

#[test]
fn display_names_and_their_words() {
    let text = "From: \"Lorena Ferrol\" <aferrol@tailspin.example>\nTo: Equipo <equipo@tailspin.example>\n\nHola, \
                soy Lorena. Ferrol firma el contrato mañana.";
    assert_eq!(persons(text), ["Lorena Ferrol", "Lorena", "Ferrol"]);
}

#[test]
fn display_names_of_mailboxes_and_bots_are_not_people() {
    for text in [
        "Build 512 passed. Sent by CI Bot <ci@builds.example>",
        "Your ticket was closed by Support Team <support@wingtip.example>.",
        "Your order is on its way. Zalando <info@zalando.example>",
        "Invoice attached. \"Billing\" <billing@adatum.example>",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn handles_give_their_name_words() {
    let text = "@tom_baker can you review, Tom Baker? Baker owns the parser and Tom wrote the tests.";
    let got = persons(text);
    assert!(got.contains(&"Baker".to_owned()) && got.contains(&"Tom".to_owned()), "{got:?}");
}

#[test]
fn mailbox_words_and_lower_case_words_are_never_propagated() {
    // "will" is a local part and a verb; "info", "support", "team" are mailbox words
    let text = "Contact: will@adventure-works.example, info@adventure-works.example, support.team@adventure-works.\
                example\n\nWe will reply. Info: the support team will call. Will you be there?";
    assert_no_person(text);
}

#[test]
fn a_salutation_and_a_signature_spread_to_the_body() {
    let text = "Dear Ms Adeyemi,\n\nas discussed, Adeyemi's claim is approved. Please tell Chidinma that the payment \
                follows.\n\nKind regards,\nMarta Silva";
    let got = persons(text);
    for want in ["Adeyemi", "Marta Silva"] {
        assert!(got.iter().any(|g| g.contains(want)), "{want}: {got:?}");
    }
}

#[test]
fn a_full_name_is_one_span_and_each_word_its_own() {
    let text = "Signed by: Anna Berg\nAnna Berg agreed. Later Anna called Ms Berg's office.";
    assert_eq!(persons(text), ["Anna Berg", "Anna Berg", "Anna", "Ms Berg"], "a title joins the span");
}

#[test]
fn a_name_found_in_one_message_is_masked_in_the_others() {
    let r = Redactor::new();
    let out = r
        .redact_messages(&[
            Message::new("user", "My manager Ingrid Haugen approved the leave."),
            Message::new("assistant", "Great. Do you want me to draft a reply?"),
            Message::new("user", "Yes, and thank Ingrid. Haugen said she likes short replies."),
        ])
        .unwrap();
    let last = &out.messages[2].parts[0];
    assert!(!last.contains("Ingrid") && !last.contains("Haugen"), "{last}");
    assert_eq!(out.messages[0].parts[0], "My manager <PERSON_1> approved the leave.");
}

#[test]
fn names_off_turns_propagation_off() {
    let r = Redactor::builder().names(false).build();
    let text = "From: priya.raman@northwind.example\n\nPriya Raman is out.";
    assert!(values(&r, text, "PERSON").is_empty());
}

// --- 2. Given names of the list in safe contexts ------------------------------------------------------------------

#[test]
fn a_given_name_before_a_surname_in_six_languages() {
    assert_persons("Helen Achterberg, 52, retired after thirty years.", &["Helen Achterberg"]);
    assert_persons("Ayer firmó el acuerdo Javier Morales Ruiz en Valencia.", &["Javier Morales Ruiz"]);
    assert_persons("Gestern hat Katrin Vogel den Vertrag unterschrieben.", &["Katrin Vogel"]);
    assert_persons("Le dossier de Julien Moreau est complet.", &["Julien Moreau"]);
    assert_persons("La pratica di Giulia Esposito è chiusa.", &["Giulia Esposito"]);
    assert_persons("O pedido de Rodrigo Quaresma foi aprovado.", &["Rodrigo Quaresma"]);
    assert_persons("María del Carmen López presentó la queja.", &["María del Carmen López"]);
    assert_persons("Our guest was Owen T. Marsh Jr today.", &["Owen T. Marsh Jr"]);
}

#[test]
fn a_given_name_alone_in_a_person_context() {
    assert_persons("I talked to Priya yesterday about the invoice.", &["Priya"]);
    assert_persons("Thanks, Fiona! See you on Friday.", &["Fiona"]);
    assert_persons("Can you ping Oliver about the release?", &["Oliver"]);
    assert_persons("Rafael won't make it to the meeting.", &["Rafael"]);
    assert_persons("Harriet's visa expires in March.", &["Harriet"]);
    assert_persons("Según Lucía, la reunión es el lunes.", &["Lucía"]);
    assert_persons("Laut Jonas ist das Paket unterwegs.", &["Jonas"]);
    assert_persons("Merci à Camille pour le rapport.", &["Camille"]);
    assert_persons("Ho parlato con Matteo ieri sera.", &["Matteo"]);
    assert_persons("Falei com Beatriz ontem à tarde.", &["Beatriz"]);
    assert_persons("Hi Sofia, the room is booked.", &["Sofia"]);
}

#[test]
fn a_given_name_alone_without_context_is_not_masked() {
    for text in ["Oliver is a good name for a dog.", "Lucía, Lucas y Martina son nombres frecuentes."] {
        let got = persons(text);
        assert!(got.len() <= 1, "{text:?}: {got:?}");
    }
}

#[test]
fn trap_given_names_that_are_words() {
    for text in [
        "May I ask a question about the invoice?",
        "Will you send the report today?",
        "Grace Period ends on Friday.",
        "Mark the date: the audit starts in June.",
        "Frank feedback is welcome.",
        "Hope you are well.",
        "Art der Ausführung: frei.",
        "Gene BRCA1 and BRCA2 were sequenced.",
        "Sunday Service starts at ten.",
        "Rosa Mosqueta es un aceite.",
    ] {
        assert_no_person(text);
    }
    assert_persons("Yesterday I met Will Turner at the station.", &["Will Turner"]);
}

#[test]
fn german_nouns_after_a_name_are_not_part_of_it() {
    // German capitalises its nouns: a noun after a given name and a surname ends the name
    assert_persons("Ich habe Anna Schmidt Bescheid gesagt, und der Bescheid vom Amt ist auch da.", &["Anna Schmidt"]);
    assert_persons("Gestern hat Lena Fischer Urlaub genommen, Urlaub ist wichtig.", &["Lena Fischer"]);
    // a given name or a particle may still follow
    assert_persons("Ich habe heute mit Anna Maria Schmidt gesprochen, sie ist nett.", &["Anna Maria Schmidt"]);
    assert_persons("Wir haben Ursula von der Leyen nicht gesehen.", &["Ursula von der Leyen"]);
    // and a run of three capitalised words is a name in the languages that write nouns in lower case
    assert_persons("Ayer llegó Lucía Fernández López con su hermana.", &["Lucía Fernández López"]);
    for text in [
        "Er studiert an der Johannes Gutenberg-Universität und ist sehr fleißig.",
        "Wir treffen uns am Karl Marx Denkmal und gehen dann zum Max Eyth See.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn trap_places_and_countries() {
    for text in [
        "We flew to Paris and Jordan in May.",
        "Flights from Sofia were cancelled.",
        "Florence is lovely in spring.",
        "We visited Victoria last year.",
        "Mañana vamos a la Sierra Dorada.",
        "Victoria Station is closed for works.",
        "Nos vemos en la calle de Tomás Berrocal, 12.",
        "On se retrouve rue Victor Hugo.",
        "Ci vediamo in via Giuseppe Verdi alle nove.",
        "Aterrizamos en el Aeropuerto Rosa Peral.",
        "Wir landen am Flughafen Neustadt Karl Wendel.",
        "The Anna Freud Centre opens at nine.",
        "Ingresado en el Hospital Universitario Gregorio Marañón.",
        "A ponte Rui Valadares está fechada.",
        "Meet me at Nils Berges plass at noon.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn trap_brands_products_and_characters() {
    for text in [
        "Ask Alexa to play some music.",
        "I bought a Calvin Klein jacket and Hugo Boss shoes.",
        "The new Mercedes is electric.",
        "She reads Harry Potter every night.",
        "We tested the Alfa Romeo Giulia on the coast.",
        "Morgan Stanley raised its forecast.",
        "A can of Dr Pepper, please.",
        "Amazon and Apple reported earnings.",
        "Emma Bovary reste une héroïne tragique.",
        "Santo António é o padroeiro de Lisboa.",
        "Para la sangría usamos Don Simón.",
        "King Charles visited Santa Lucia.",
        "Papst Johannes Paul II besuchte Polen.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn trap_specimen_names() {
    for text in [
        "Example: John Doe, 1 Main Street.",
        "Beispiel: Max Mustermann, Musterstraße 1.",
        "Nome di esempio: Mario Rossi.",
        "Exemplo: Fulano de Tal.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn texts_in_lower_case_or_without_names_are_untouched() {
    assert_no_person("the quick brown fox jumps over the lazy dog. may i ask will to help?");
    assert_no_person("Release notes: Parser, Lexer and Runtime were updated on Monday.");
}

// --- 3. ORGANIZATION (always on) ----------------------------------------------------------------------------------

fn orgs(text: &str) -> Vec<String> {
    values(&Redactor::new(), text, "ORGANIZATION")
}

#[test]
fn organisations_are_always_found() {
    let text = "The contract with Northwind Traders Ltd ends in May.";
    assert_eq!(orgs(text), ["Northwind Traders Ltd"]);
    let no_names = Redactor::builder().names(false).quasi(true).special(true).build();
    assert_eq!(values(&no_names, text, "ORGANIZATION"), ["Northwind Traders Ltd"]);
}

#[test]
fn names_before_legal_forms() {
    assert_eq!(orgs("Acme, Inc. and Müller & Söhne GmbH signed."), ["Acme, Inc.", "Müller & Söhne GmbH"]);
    assert_eq!(orgs("Talleres Pérez S.L. y Rossi S.p.A. facturan."), ["Talleres Pérez S.L.", "Rossi S.p.A."]);
    assert_eq!(
        orgs("Pagamos hoje a Construções Silva, Lda. e à Rossi Lda."),
        ["Construções Silva, Lda.", "Rossi Lda."]
    );
    assert_eq!(orgs("Contoso B.V. and Wombat Pty Ltd merged."), ["Contoso B.V.", "Wombat Pty Ltd"]);
    assert_eq!(orgs("Le client Dupont SAS a payé."), ["Dupont SAS"]);
    assert_eq!(orgs("At Smith & Co. we bake."), ["Smith & Co."]);
    assert_eq!(orgs("Initech LLC hired two engineers."), ["Initech LLC"]);
}

#[test]
fn organisations_of_corporate_mail_domains() {
    assert_eq!(orgs("Fabrikam will invoice you. Contact: lena@fabrikam.example"), ["Fabrikam"]);
    assert!(orgs("Gmail is down again: anna@gmail.com").is_empty(), "free mail");
    assert!(orgs("write to anna@fabrikam.example").is_empty(), "the name is not in the text");
}

#[test]
fn trap_legal_form_lookalikes() {
    for text in [
        "his blood type is AB and he likes co ops",
        "Call Co Durham tomorrow.",
        "Prices inc. VAT are shown.",
        "Sa 12.10. geschlossen.",
        "The SA node sets the heart rate.",
    ] {
        assert!(orgs(text).is_empty(), "{text:?}: {:?}", orgs(text));
    }
}

#[test]
fn organisations_and_people_together() {
    let r = Redactor::new();
    let text = "Hola Marta,\n\nTalleres Pérez S.L. confirma la cita. Pregunta a Javier por el presupuesto.";
    let kinds: Vec<(String, String)> =
        r.analyze(text).unwrap().matches.into_iter().map(|m| (m.kind, m.value)).collect();
    assert!(kinds.contains(&("ORGANIZATION".into(), "Talleres Pérez S.L.".into())), "{kinds:?}");
    assert!(kinds.contains(&("PERSON".into(), "Marta".into())), "{kinds:?}");
    assert!(kinds.contains(&("PERSON".into(), "Javier".into())), "{kinds:?}");
}

#[test]
fn place_and_building_nouns_after_a_given_name_name_a_place() {
    for text in [
        "We walked in Victoria Park, then past Hyde Park Corner to Regent's Park.",
        "Take the Elizabeth Line to Paddington, then the Northern Line.",
        "The concert is at Albert Hall; tea is at Alexandra Palace and Grace Church is next door.",
        "Bake a Victoria Sponge and some Madeleine Cakes.",
        "Rose Garden opens at nine; Holly Field is muddy and Victoria Gate is closed.",
    ] {
        assert_no_person(text);
    }
    // the same nouns are frequent family names
    assert_persons("Yesterday I met Anna Hall and Jessica Park at the office.", &["Anna Hall", "Jessica Park"]);
    // a family name that is also a place noun is masked again only next to another name word
    assert_persons("Thanks, Jessica Park. We walked past Hyde Park Corner.", &["Jessica Park"]);
    assert_persons(
        "Dear Mr Park,\n\nPark Avenue is closed, so we meet at Hyde Park. Park will bring the keys.",
        &["Mr Park", "Park"],
    );
}

#[test]
fn a_place_noun_after_an_elided_article_names_a_place() {
    for text in [
        "Je pars de l'aéroport Charles de Gaulle ; la place Charles de Gaulle est loin.",
        "Il est à l'hôpital Georges Pompidou. Le Centre Georges Pompidou est fermé.",
        "Lavoro all'istituto Mario Negri da due anni.",
        "Atterriamo all'aeroporto Leonardo da Vinci alle otto.",
    ] {
        assert_no_person(text);
    }
}

#[test]
fn a_name_after_a_preposition_of_motion_is_a_person() {
    assert_persons("I bumped into Sarah Jones at the station.", &["Sarah Jones"]);
    assert_persons("We ran into Maria Lopez yesterday.", &["Maria Lopez"]);
    assert_persons("Please look into Daniel Okafor's account.", &["Daniel Okafor"]);
    assert_persons("Ich habe nach Anna Schmidt gefragt.", &["Anna Schmidt"]);
    // "jusqu'à" before a full name and a station noun still names the station
    assert_no_person("Prenez la ligne 4 jusqu'à Pierre Curie, puis changez.");
}

#[test]
fn storms_ships_and_languages_named_like_people_are_things() {
    for text in [
        "Storm Isabel is expected tomorrow. Hurricane Milton hit the coast.",
        "Tropical Storm Laura will weaken; Sturm Sabine zog über das Land.",
        "The Mary Rose was raised in 1982.",
        "For numerical work, Julia is fast and Ada is still used in avionics.",
        "Rosemary is drought tolerant and smells good.",
    ] {
        assert_no_person(text);
    }
    assert_persons("Thanks, Julia. Julia Novak will join the call.", &["Julia", "Julia Novak"]);
}

#[test]
fn a_surname_that_starts_like_a_place_noun_is_a_surname() {
    // "huis", "kerk" and "kirke" are whole place nouns, not stems: "Huisman" and "Kirkegaard" are family names
    assert_persons("Neem contact op met Peter Huisman over de offerte.", &["Peter Huisman"]);
    assert_persons("Jeg har talt med Anna Kirkegaard i dag.", &["Anna Kirkegaard"]);
}

#[test]
fn brands_and_titles_named_like_people_are_not_people() {
    for text in [
        "Compré una camisa en Massimo Dutti y unos zapatos en Adolfo Domínguez.",
        "Ich kaufe eine Jacke von Jack Wolfskin und Jeans von Tom Tailor.",
        "A glass of Pedro Ximénez, then Jim Beam on the rocks.",
    ] {
        assert_no_person(text);
    }
    // a given name propagated from a person is not masked at the start of a title or a brand
    assert_persons("Jane Austen wrote novels; Jane Eyre was written by a Brontë.", &["Jane Austen"]);
}

#[test]
fn a_name_word_confirmed_inside_a_sentence_is_masked_at_a_sentence_start_too() {
    // "Iris" is also a flower: alone it needs a sentence around it, then it is a person everywhere in the text
    let text = "Pupil: Iris Brouwersma, class 2B\n\nThe school reported Iris after the holidays.\n\nIris says the \
                lessons are hard.";
    assert_persons(text, &["Iris Brouwersma", "Iris", "Iris"]);
}

#[test]
fn a_family_name_masked_in_a_person_context_is_not_repeated_in_a_product() {
    let text = "Ferdinand Porsche founded the firm. Later Porsche said it was his best car. He drove a Porsche 911.";
    assert_persons(text, &["Ferdinand Porsche", "Porsche"]);
}
