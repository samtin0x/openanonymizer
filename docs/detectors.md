# Detectors

This page lists every entity type the engine reports, what it covers and the evidence behind it. The `reason` of
a match names that evidence. Every type is covered by the golden outputs ([golden.md](golden.md)).

| Type | What | Evidence |
|---|---|---|
| `EMAIL` | e-mail addresses, incl. Unicode local parts and domains | pattern |
| `ADDRESS` | postal addresses in any language: street lines with a house number, postcodes with their street and city, labelled address fields, Chinese / Japanese / Korean / Thai addresses, address records in JSON and tables | address, structured |
| `CARD`, `CARD_UNVERIFIED` | payment card numbers; unverified = labelled but failing Luhn / issuer checks | checksum, context |
| `IBAN`, `IBAN_UNVERIFIED` | IBANs in any case and with any separators; unverified = labelled, failing mod-97 | checksum, context |
| `SECRET`, `SECRET_UNVERIFIED` | API keys, tokens, private keys, credentials in config and logs (138 provider rules) | pattern, context |
| `PHONE`, `PHONE_UNVERIFIED` | phone numbers: international ('+', '00') valid or possible in their plan, national layouts valid in one of 36 plans, numbers after a phone word or a verb of calling; unverified = named as a phone but outside every plan | pattern, shape, context |
| `ES_DNI`, `ES_NIE` | Spanish DNI and NIE | checksum, context |
| `IT_CODICE_FISCALE` | Italian codice fiscale | checksum |
| `FR_NIR` | French social security number | checksum |
| `DE_STEUER_ID` | German tax ID | checksum |
| `PL_PESEL` | Polish PESEL | checksum |
| `NL_BSN` | Dutch BSN | checksum |
| `PT_NIF` | Portuguese NIF | checksum |
| `SE_PERSONNUMMER` | Swedish personal identity number | checksum |
| `FI_HETU` | Finnish personal identity code | checksum, shape |
| `UK_NINO` | UK National Insurance number | checksum |
| `EU_VAT`, `DE_USTID`, `FR_SIREN`, `IT_PIVA`, `DK_CVR`, `US_EIN`, ... (49 types), `COMPANY_ID_UNVERIFIED` | company VAT, register and tax numbers after a company-ID label in any supported language, and country-prefixed EU VAT numbers; unverified = labelled and shaped like a company ID, but accepted by no scheme | checksum, context |
| `<KIND>_PARTIAL` | partly disclosed values: masked runs (`**** **** **** 4417`, `***-**-4417`), last-N phrases (`Visa ending in 4417`) and partial-value fields (`card_tail: 4417`), typed by layout or the nearest cue (`CARD_PARTIAL`, `PHONE_PARTIAL`, `US_SSN_PARTIAL`, ...) | pattern, context |
| `CARD_EXPIRY` | a card's MM/YY expiry date right after a detected card number or tail | pattern |
| `DATE_OF_BIRTH` | a date the text says is a birth date (label, birth verb, birthday, table column, age), 34 languages | context, structured |
| `IP_ADDRESS` | public IPv4 / IPv6 addresses about a person (log-in, account, ban, home connection, access log); never infrastructure or special-purpose ranges | context, structured, pattern, shape (strict) |
| `IMEI`, `IMEI_UNVERIFIED` | handset IMEI / IMEISV after a label or next to a named handset; unverified = labelled, failing Luhn | checksum, context |
| `MAC_ADDRESS` | MAC addresses (separated octets, Cisco groups, labelled hex), not group, documentation or placeholder addresses | pattern, context |
| `GEO_COORDINATES` | coordinates and map share links of a person's location, not landmarks or places in a guide | context |
| `LICENSE_PLATE` | vehicle registration plates of 33 national layouts after a plate label or a vehicle word | context |
| `PASSPORT`, `DRIVER_LICENSE` | passport and driving-licence numbers after a document noun, in the next dialogue turn or a table column | context |
| `PROFILE_URL` | profile URLs of social, professional and code platforms | pattern |
| `USERNAME` | usernames after a label, @mentions, username columns, chat speakers, handles next to a name | pattern, context, structured, shape |
| `PERSON` | people's names. From rules (on by default): name and role fields in forms, JSON, `key=value`, XML, SQL and tables; greetings, closings and signatures of letters; chat and transcript speakers; quoted e-mail authors; e-mail display names (`"Sarah Jones" <...>`); in running text, a given name of the built-in list (about 3,000 given names of English, Spanish, German, French, Italian and Portuguese speakers) before a surname, a title before a surname ("Dr Quayle", "Frau Lindqvist"), or a given name alone in a clear person context. Every other occurrence of the name, its parts and matching e-mail local parts or handles (`sarah.jones`, `sjones`) is masked too, across all messages of a chat request. Not organisations, placeholders, role words, places, brands or characters named after a person ("Victoria Station", "Calvin Klein", "Harry Potter"), or given names that are common words alone ("May", "Will", "Grace"). In `full` mode the name tagger also finds names in running text the rules miss, with their given and family names as `parts` ([modes.md](modes.md)) | context, model |
| `ORGANIZATION` | always on: a capitalised name before a legal form ("Northwind Traders Ltd", "Talleres Pérez S.L.", "Rossi S.p.A.") and the organisation a corporate e-mail domain names when the text writes it ("Fabrikam" with `@fabrikam.example`; not free mail providers). A firm's name can point to the person behind it. In `full` mode the name tagger also finds them; never generic nouns ("the team"), weekdays or months | context, model |
| `QUASI_AGE`, `QUASI_GENDER`, `QUASI_NATIONALITY`, `QUASI_OCCUPATION`, `QUASI_PLACE` | opt-in: values of age, sex or gender, nationality, occupation, and city or place-of-birth fields, and an age or gender after a person's name, in a text that names a person | context |
| `SPECIAL_HEALTH`, `SPECIAL_RELIGION`, `SPECIAL_ETHNICITY`, `SPECIAL_CRIMINAL`, `SPECIAL_POLITICS`, `SPECIAL_BIOMETRIC` | opt-in: values of diagnosis, medical history, religion, ethnic origin, criminal record, party or trade-union membership and genetic or biometric fields, in a text that names a person | context |

Values are also found when written with spaces, dots or dashes between characters, with look-alike letters for
digits (`l` for `1`, `O` for `0`), with zero-width characters, in other scripts' digits (Arabic-Indic, fullwidth,
Devanagari, ...) or spelled out in words. The national ID registry adds a type per layout (`BR_CPF`, `KR_RRN`,
`TR_TCKN`, ...), and cue-bound values without a checksum are typed by their label (`NATIONAL_ID`, `TAX_ID`,
`HEALTH_ID`, ...). 129 types occur on the golden corpus.
