"""Shared fixtures: the smoke texts and the JSON every binding must reproduce (bindings/smoke)."""
import json
from pathlib import Path

import pytest

import openanonymizer

SMOKE = Path(__file__).resolve().parents[2] / "smoke"


@pytest.fixture(scope="session")
def redactor() -> openanonymizer.Redactor:
    # a fixed "today", so the date-dependent checks cannot change the expectations
    r = openanonymizer.Redactor(today=(2026, 1, 15))
    r.warm_up()
    return r


@pytest.fixture(scope="session")
def smoke_texts() -> list:
    return json.loads((SMOKE / "texts.json").read_text(encoding="utf-8"))


@pytest.fixture(scope="session")
def smoke_expected() -> list:
    return (SMOKE / "expected.jsonl").read_text(encoding="utf-8").splitlines()


@pytest.fixture(scope="session")
def smoke_key() -> bytes:
    return (SMOKE / "placeholder.key").read_bytes()


@pytest.fixture(scope="session")
def smoke_expected_keyed() -> list:
    return (SMOKE / "expected_keyed.jsonl").read_text(encoding="utf-8").splitlines()
