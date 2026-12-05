"""The Python API of the openanonymizer package: results, options, errors, batches and threads.

Every value below is synthetic (computed check digits, example.org addresses).
"""
import hashlib
import hmac
import json
import re
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor

import pytest

import openanonymizer
from openanonymizer import IncompleteScanError, InputTooLargeError, Match, Redaction, Redactor

DNI = "48213067F"  # synthetic Spanish DNI with a valid check letter


# ---- module -------------------------------------------------------------------------------------------------------


def test_public_names():
    assert sorted(openanonymizer.__all__) == [
        "IncompleteScanError",
        "InputTooLargeError",
        "JudgeError",
        "JudgeModelError",
        "Match",
        "ModelDownloadError",
        "NoRandomError",
        "Redaction",
        "Redactor",
        "__version__",
        "download_model",
    ]
    assert re.fullmatch(r"\d+\.\d+\.\d+(?:[-+].+)?", openanonymizer.__version__)
    assert Match.__module__ == Redactor.__module__ == "openanonymizer"


# ---- results ------------------------------------------------------------------------------------------------------


def test_redact_text_returns_text_and_matches(redactor):
    text, matches = redactor.redact_text(f"Mi DNI es {DNI}, mail ana.example@example.org")
    assert text == "Mi DNI es <ES_DNI_1>, mail <EMAIL_1>"
    assert [(m.start, m.end, m.type, m.value, m.reason) for m in matches] == [
        (10, 19, "ES_DNI", DNI, "checksum"),
        (26, 49, "EMAIL", "ana.example@example.org", "pattern"),
    ]


def test_offsets_are_code_points(redactor):
    # str indexing in Python is by code point, so offsets slice the input directly
    s = f"\N{GRINNING FACE} café 日本 DNI {DNI}"
    (m,) = redactor.analyze(s)
    assert s[m.start : m.end] == DNI


def test_placeholders_are_stable_within_a_text(redactor):
    text, matches = redactor.redact_text("a@example.org, b@example.org, a@example.org")
    assert text == "<EMAIL_1>, <EMAIL_2>, <EMAIL_1>"
    assert len(matches) == 3


def test_analyze_equals_the_matches_of_redact_text(redactor, smoke_texts):
    for t in smoke_texts:
        got = [(m.start, m.end, m.type, m.value, m.reason) for m in redactor.analyze(t)]
        want = [(m.start, m.end, m.type, m.value, m.reason) for m in redactor.redact_text(t)[1]]
        assert got == want, t


def test_json_is_the_shared_cross_binding_result(smoke_texts, smoke_expected):
    # the default redactor (system clock) is what bindings/smoke compares
    r = Redactor()
    assert [r.redact_text_json(t) for t in smoke_texts] == smoke_expected


def test_json_offsets(redactor):
    s = f"Ünïcödé DNI {DNI}"
    out = json.loads(redactor.redact_text_json(s))
    (m,) = out["matches"]
    assert s[m["start"] : m["end"]] == DNI
    assert s.encode()[m["byte_start"] : m["byte_end"]].decode() == DNI
    assert out["text"] == "Ünïcödé DNI <ES_DNI_1>"


@pytest.mark.parametrize("text", ["", "abcd", "nothing to see here", "\N{GRINNING FACE}" * 3])
def test_text_without_findings(redactor, text):
    assert redactor.redact_text(text) == (text, [])
    assert redactor.analyze(text) == []
    assert json.loads(redactor.redact_text_json(text)) == {"text": text, "matches": [], "complete": True}


def test_nul_characters_pass_through(redactor):
    s = "a\x00b mail ana.example@example.org"
    text, (m,) = redactor.redact_text(s)
    assert text == "a\x00b mail <EMAIL_1>"
    assert m.type == "EMAIL"


def test_match_is_read_only_and_has_a_repr(redactor):
    (m,) = redactor.analyze(f"DNI {DNI}")
    assert repr(m) == f'Match(start=4, end=13, type="ES_DNI", value="{DNI}", reason="checksum")'
    with pytest.raises(AttributeError):
        m.start = 0


# ---- chat requests ------------------------------------------------------------------------------------------------


CHAT = [
    {"role": "user", "content": "my DNI is 4821"},
    {"role": "assistant", "content": "go on"},
    {"role": "user", "content": [{"type": "text", "text": "3067F, mail ana.example@example.org"}]},
    {"role": "assistant", "content": "noted ana.example@example.org", "name": "bot"},
]


def test_redact_messages_shares_one_mapping_and_joins_split_values(redactor):
    out, info = redactor.redact_messages(CHAT)
    assert out == [
        {"role": "user", "content": "my DNI is <ES_DNI_1>"},
        {"role": "assistant", "content": "go on"},
        {"role": "user", "content": [{"type": "text", "text": "<ES_DNI_CONT_1>, mail <EMAIL_1>"}]},
        {"role": "assistant", "content": "noted <EMAIL_1>", "name": "bot"},
    ]
    assert [(f["message"], f["part"], f["start"], f["end"], f["placeholder"]) for f in info["findings"]] == [
        (0, None, 10, 14, "<ES_DNI_1>"),
        (2, 0, 0, 5, "<ES_DNI_CONT_1>"),
        (2, 0, 12, 35, "<EMAIL_1>"),
        (3, None, 6, 29, "<EMAIL_1>"),
    ]
    assert info["placeholders"]["<ES_DNI_CONT_1>"] == {"type": "ES_DNI_CONT", "value": DNI}
    assert info["texts"] == 4 and info["engine_ms"] >= 0
    assert CHAT[0]["content"] == "my DNI is 4821", "the input is not modified"


def test_redact_messages_json_is_the_shared_result(redactor):
    out, info = redactor.redact_messages(CHAT)
    shared = json.loads(redactor.redact_messages_json(json.dumps(CHAT)))
    assert shared["messages"] == out
    assert {k: v for k, v in info.items() if k != "engine_ms"} == {k: v for k, v in shared.items() if k != "messages"}


def test_cross_message_option():
    r = Redactor(cross_message=False, today=(2026, 1, 15))
    out, info = r.redact_messages(CHAT[:3])
    assert out[0]["content"] == "my DNI is 4821"
    assert [f["placeholder"] for f in info["findings"]] == ["<EMAIL_1>"]


@pytest.mark.parametrize("bad", ["", "{}", "[1]", "[{"])
def test_a_bad_chat_request_is_a_value_error(redactor, bad):
    with pytest.raises(ValueError, match="chat request"):
        redactor.redact_messages_json(bad)


def test_unserialisable_messages_are_a_type_error(redactor):
    with pytest.raises(TypeError):
        redactor.redact_messages([{"role": "user", "content": "x", "extra": object()}])
    with pytest.raises(ValueError, match="not an object"):
        redactor.redact_messages(["just a string"])


# ---- keyed placeholders -------------------------------------------------------------------------------------------

KEY = b"a synthetic placeholder key"


def keyed_tag(kind, value, digits=12, key=KEY):
    digest = hmac.new(key, f"{kind}\x1f{value}".encode(), hashlib.sha256).hexdigest()
    return f"<{kind}_{digest[:digits]}>"


def test_placeholders_are_numbered_by_default(redactor):
    assert not redactor.keyed_placeholders
    assert redactor.redact_text(f"DNI {DNI}")[0] == "DNI <ES_DNI_1>"


def test_a_keyed_placeholder_is_the_hmac_of_type_and_value():
    r = Redactor(today=(2026, 1, 15), placeholder_key=KEY)
    assert r.keyed_placeholders
    text, _ = r.redact_text(f"DNI {DNI}, mail ana.example@example.org, again {DNI}")
    dni, email = keyed_tag("ES_DNI", DNI), keyed_tag("EMAIL", "ana.example@example.org")
    assert text == f"DNI {dni}, mail {email}, again {dni}"
    short = Redactor(today=(2026, 1, 15), placeholder_key=KEY, placeholder_length=8)
    assert short.redact_text(f"DNI {DNI}")[0] == f"DNI {keyed_tag('ES_DNI', DNI, 8)}"
    as_str = Redactor(today=(2026, 1, 15), placeholder_key=KEY.decode())
    assert as_str.redact_text_json(f"DNI {DNI}") == r.redact_text_json(f"DNI {DNI}"), "a str key is its UTF-8"


def test_keyed_placeholders_are_stable_across_redactors_and_chat():
    a = Redactor(today=(2026, 1, 15), placeholder_key=KEY)
    b = Redactor(today=(2026, 1, 15), placeholder_key=bytes(KEY))
    assert a.redact_text_json("mail ana.example@example.org") == b.redact_text_json("mail ana.example@example.org")
    out, info = b.redact_messages(CHAT)
    email = keyed_tag("EMAIL", "ana.example@example.org")
    assert out[3]["content"] == f"noted {email}"
    assert out[0]["content"] == f"my DNI is {keyed_tag('ES_DNI', DNI)}"
    assert info["placeholders"][email] == {"type": "EMAIL", "value": "ana.example@example.org"}


def test_keyed_json_is_the_shared_cross_binding_result(smoke_texts, smoke_key, smoke_expected_keyed):
    r = Redactor(placeholder_key=smoke_key)
    assert [r.redact_text_json(t) for t in smoke_texts] == smoke_expected_keyed
    assert r.redact_batch_json(smoke_texts) == smoke_expected_keyed


@pytest.mark.parametrize("key", [b"", ""])
def test_an_empty_placeholder_key_is_a_value_error(key):
    with pytest.raises(ValueError, match="placeholder_key"):
        Redactor(placeholder_key=key)


def test_a_placeholder_key_must_be_bytes_or_str():
    with pytest.raises(TypeError, match="placeholder_key"):
        Redactor(placeholder_key=1234)


@pytest.mark.parametrize("digits", [0, 7, 17, 64])
def test_a_placeholder_length_outside_8_to_16_is_a_value_error(digits):
    with pytest.raises(ValueError, match="placeholder_length"):
        Redactor(placeholder_key=KEY, placeholder_length=digits)


# ---- options ------------------------------------------------------------------------------------------------------


def test_spoken_option():
    s = "call four eight two one three zero six seven F please"
    assert [m.type for m in Redactor(today=(2026, 1, 15)).analyze(s)] == ["ES_DNI"]
    assert Redactor(spoken=False, today=(2026, 1, 15)).analyze(s) == []


def test_options_are_keyword_only():
    with pytest.raises(TypeError):
        Redactor("fast")


def test_a_judge_mode_needs_its_model(monkeypatch, tmp_path):
    monkeypatch.delenv("OPENANONYMIZER_JUDGE_DIR", raising=False)
    # no published model in an empty cache, and no download
    monkeypatch.setenv("OPENANONYMIZER_CACHE_DIR", str(tmp_path))
    monkeypatch.setenv("OPENANONYMIZER_OFFLINE", "1")
    assert Redactor(mode="fast").mode == "fast"
    with pytest.raises(ValueError, match="fast"):
        Redactor(mode="recall")
    for former, now in (("precise", "fast"), ("strict", "full"), ("balanced", "full")):
        with pytest.raises(ValueError, match=f"mode '{former}' was renamed to '{now}'"):
            Redactor(mode=former)
    for mode in ("full",):
        with pytest.raises(openanonymizer.JudgeModelError):
            Redactor(mode=mode)
        with pytest.raises(openanonymizer.JudgeModelError):
            Redactor(mode=mode, judge_model="/nonexistent/judge/model")


@pytest.mark.parametrize("today", [(2026, 1), "2026-01-15", 20260115, (2026, "1", 15)])
def test_today_must_be_a_date_or_a_year_month_day_tuple(today):
    with pytest.raises((TypeError, ValueError)):
        Redactor(today=today)


@pytest.mark.parametrize("today", [(2026, 2, 29), (2026, 13, 1), (0, 1, 1), (2026, 4, 31)])
def test_today_must_be_a_calendar_date(today):
    with pytest.raises(ValueError, match="invalid date"):
        Redactor(today=today)


def test_today_can_be_a_datetime_date():
    import datetime

    s = f"DNI {DNI}"
    assert Redactor(today=datetime.date(2026, 1, 15)).analyze(s)[0].type == "ES_DNI"
    assert Redactor(today=datetime.date(2026, 1, 15)).redact_text_json(s) == Redactor(
        today=(2026, 1, 15)
    ).redact_text_json(s)


# ---- limits -------------------------------------------------------------------------------------------------------


def test_the_default_size_limit_is_10_mib(redactor):
    assert redactor.max_input_bytes == 10 * 1024 * 1024
    assert issubclass(InputTooLargeError, ValueError)


def test_an_input_over_the_size_limit_raises_before_any_work():
    r = Redactor(today=(2026, 1, 15), max_input_bytes=16)
    fits = f"DNI {DNI} \N{LATIN SMALL LETTER E WITH ACUTE}"  # 16 UTF-8 bytes
    assert [m.type for m in r.analyze(fits)] == ["ES_DNI"]
    over = fits + "!"
    for call in (r.analyze, r.redact_text, r.redact_text_json):
        with pytest.raises(InputTooLargeError, match="17 bytes, the limit is 16"):
            call(over)
    with pytest.raises(InputTooLargeError):
        r.redact_batch_json([fits, over])
    with pytest.raises(InputTooLargeError):
        r.redact_messages([{"role": "user", "content": "x" * 64}])
    with pytest.raises(InputTooLargeError):
        r.redact_messages_json(json.dumps([{"role": "user", "content": "x"}]))


def test_the_chat_size_limit_counts_utf8_bytes_not_json_escapes():
    text = "\N{CJK UNIFIED IDEOGRAPH-4E2D}" * 300  # 900 UTF-8 bytes, 1,800 as \\u escapes
    r = Redactor(today=(2026, 1, 15), max_input_bytes=1000)
    assert r.redact(text).complete
    redacted, _ = r.redact_messages([{"role": "user", "content": text}])
    assert redacted[0]["content"] == text


def test_non_finite_numbers_in_a_chat_request_are_a_value_error(redactor):
    with pytest.raises(ValueError):
        redactor.redact_messages([{"role": "user", "content": "x", "temperature": float("nan")}])


def test_redact_says_whether_the_scan_was_complete(redactor):
    out = redactor.redact(f"Mi DNI es {DNI}")
    assert isinstance(out, Redaction)
    assert (out.text, out.complete) == ("Mi DNI es <ES_DNI_1>", True)
    assert [m.type for m in out.matches] == ["ES_DNI"]
    assert json.loads(redactor.redact_text_json("plain text"))["complete"] is True
    _, info = redactor.redact_messages([{"role": "user", "content": f"DNI {DNI}"}])
    assert info["complete"] is True


@pytest.mark.parametrize("policy", ["mask", "refuse", "report"])
def test_every_limit_policy_is_accepted(policy):
    r = Redactor(today=(2026, 1, 15), limit_policy=policy)
    assert r.redact(f"DNI {DNI}").complete
    assert issubclass(IncompleteScanError, ValueError)


def test_an_unknown_limit_policy_is_a_value_error():
    with pytest.raises(ValueError, match="limit_policy"):
        Redactor(limit_policy="ignore")


@pytest.mark.parametrize("setting", ["auto", "always", "off"])
def test_every_names_model_is_accepted(setting):
    # fast mode never runs the name tagger, so each setting leaves the rules' names as they are
    r = Redactor(today=(2026, 1, 15), names_model=setting)
    assert [m.type for m in r.analyze(PERSON_RECORD)] == ["PERSON"]


def test_an_unknown_names_model_is_a_value_error():
    for bad in ("sometimes", "Auto", ""):
        with pytest.raises(ValueError, match="names_model"):
            Redactor(names_model=bad)
    with pytest.raises(TypeError):
        Redactor(names_model=None)
    with pytest.raises(TypeError, match="orgs"):
        Redactor(orgs=True)  # removed: organisations are always found


def test_the_size_limit_must_be_a_non_negative_int():
    for bad in (-1, 1.5, "10"):
        with pytest.raises((TypeError, ValueError, OverflowError)):
            Redactor(max_input_bytes=bad)


# ---- errors -------------------------------------------------------------------------------------------------------


@pytest.mark.parametrize("method", ["redact_text", "analyze", "redact_text_json"])
@pytest.mark.parametrize("bad", [None, 42, b"bytes", ["a list"]])
def test_non_str_input_is_a_type_error(redactor, method, bad):
    with pytest.raises(TypeError):
        getattr(redactor, method)(bad)


def test_lone_surrogates_cannot_be_encoded(redactor):
    # a str that is not valid Unicode text (as from surrogateescape decoding) is rejected, not mangled
    with pytest.raises(UnicodeEncodeError):
        redactor.redact_text("bad \ud800 text")


def test_batch_rejects_non_str_items(redactor):
    with pytest.raises(TypeError):
        redactor.redact_batch_json(["ok", 2])
    with pytest.raises(TypeError):
        redactor.redact_batch_json("not a list")


# ---- batches and threads ------------------------------------------------------------------------------------------


def test_batch_equals_one_call_per_text(redactor, smoke_texts):
    texts = smoke_texts * 3 + ["", "nothing"]
    assert redactor.redact_batch_json(texts) == [redactor.redact_text_json(t) for t in texts]
    assert redactor.redact_batch_json([]) == []


def test_one_redactor_shared_by_threads(redactor, smoke_texts):
    want = [redactor.redact_text_json(t) for t in smoke_texts]
    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(lambda _: [redactor.redact_text_json(t) for t in smoke_texts], range(16)))
    assert all(r == want for r in results)


def test_warm_up_is_idempotent(redactor):
    redactor.warm_up()
    redactor.warm_up()


def test_calls_release_the_gil(redactor, smoke_texts):
    """A native call must let other Python threads run while it works.

    The worker times one long native call; the main thread samples the clock about every millisecond while it
    gets to run. With the GIL held for the call, no sample can fall in the middle half of the call (checked
    against sorted(), which holds the GIL, and zlib.compress(), which releases it).
    """
    batch = smoke_texts * 400
    window = {}

    def worker():
        window["start"] = time.perf_counter()
        redactor.redact_batch_json(batch)
        window["end"] = time.perf_counter()

    old = sys.getswitchinterval()
    sys.setswitchinterval(0.001)
    samples = []
    try:
        t = threading.Thread(target=worker)
        t.start()
        last = 0.0
        while t.is_alive():
            now = time.perf_counter()
            if now - last >= 0.001:
                samples.append(now)
                last = now
        t.join()
    finally:
        sys.setswitchinterval(old)
    start, end = window["start"], window["end"]
    assert end - start > 0.05, "the native call was too short to measure; grow the batch"
    quarter = (end - start) / 4
    assert any(start + quarter < x < end - quarter for x in samples), "no other thread ran during the native call"


PERSON_RECORD = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension"


def test_person_finders_are_options():
    def kinds(r):
        return [m.type for m in r.analyze(PERSON_RECORD)]

    assert kinds(Redactor()) == ["PERSON"]
    assert kinds(Redactor(quasi=True, special=True)) == ["PERSON", "QUASI_AGE", "SPECIAL_HEALTH"]
    assert kinds(Redactor(names=False)) == []
    company = "Talleres Pérez S.L. y Marta"
    # organisations are always found, whatever the categories
    assert [m.type for m in Redactor().analyze(company)] == ["ORGANIZATION"]
    assert [m.type for m in Redactor(names=False, quasi=True, special=True).analyze(company)] == ["ORGANIZATION"]
    letter = Redactor().redact_text("Hi Priya,\n\nsee you.\n\nCheers,\nTom")[0]
    assert letter == "Hi <PERSON_1>,\n\nsee you.\n\nCheers,\n<PERSON_2>"


# ---- surrogates ---------------------------------------------------------------------------------------------------


def test_surrogates_keep_the_layout_and_drop_the_value():
    r = Redactor(replace="surrogate", placeholder_key=b"a synthetic surrogate key")
    assert (r.replace, r.surrogate_profile, r.keyed_placeholders) == ("surrogate", "invalid", False)
    text, matches = r.redact_text("Llámame al +34 612 345 678, DNI " + DNI)
    assert text.startswith("Llámame al +34 ") and "612 345 678" not in text and DNI not in text
    assert [m.type for m in matches] == ["PHONE", "ES_DNI"]
    assert text == r.redact_text("Llámame al +34 612 345 678, DNI " + DNI)[0]
    out = json.loads(r.redact_text_json("DNI " + DNI))
    assert "placeholder" not in out["matches"][0] and out["surrogate_version"] == "v1"
    assert out["text"] == "DNI " + out["matches"][0]["replacement"]
    red = r.redact("DNI " + DNI)
    assert red.text == "DNI " + red.replacements[0] and red.replacements[0] != DNI
    assert Redactor().redact("DNI " + DNI).replacements == ["<ES_DNI_1>"]
    assert issubclass(openanonymizer.NoRandomError, ValueError)
    with pytest.raises(ValueError):
        Redactor(replace="surrogate", placeholder_key=b"short")


def test_surrogate_release_and_manifest():
    r = Redactor(replace="surrogate", surrogate_profile="valid")
    release, mapping = r.redact_release("DNI " + DNI)
    assert DNI not in release and DNI in mapping
    assert json.loads(release)["surrogate_profile"] == "valid"
    manifest = json.loads(r.manifest([release]))
    assert manifest["types"]["ES_DNI"]["count"] == 1
    assert manifest["options"]["key"] == {"source": "random per mapping", "id": None}
    with pytest.raises(ValueError):
        r.manifest(["not a result"])


def test_replace_options():
    assert Redactor(placeholder_key=b"k").replace == "keyed"
    assert Redactor(placeholder_key=b"k", replace="placeholder").redact_text("DNI " + DNI)[0] == "DNI <ES_DNI_1>"
    for bad in [dict(replace="keyed"), dict(replace="fake"), dict(surrogate_profile="loose")]:
        with pytest.raises(ValueError):
            Redactor(**bad)
    for former, now in (("strict", "invalid"), ("utility", "valid")):
        with pytest.raises(ValueError, match=f"surrogate profile '{former}' was renamed to '{now}'"):
            Redactor(replace="surrogate", surrogate_profile=former)
