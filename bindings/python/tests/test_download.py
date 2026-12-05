"""The published model in the cache: download_model(), the typed errors and where a judge-mode Redactor finds
its model. A local HTTP server stands in for Hugging Face (OPENANONYMIZER_MODEL_BASE_URL); its files are not the
model, so every download here fails its SHA-256 check. Nothing here loads a model or a runtime library."""
import http.server
import importlib
import sys
import threading
from pathlib import Path

import pytest

import openanonymizer
from openanonymizer import JudgeModelError, ModelDownloadError, Redactor, download_model
from openanonymizer import _runtime

# the revision of the published model (crates/openanonymizer-model/src/published.rs)
REVISION = "0660a2bba0fadc8e161172f899d329326098f0be"


class FakeHub(http.server.BaseHTTPRequestHandler):
    """Serves the same small body for every path, and records the paths asked for."""

    body = b"not the judge model"
    paths: list = []

    def do_GET(self):  # noqa: N802 (the http.server name)
        FakeHub.paths.append(self.path)
        self.send_response(200)
        self.send_header("Content-Length", str(len(self.body)))
        self.end_headers()
        self.wfile.write(self.body)

    def log_message(self, *args):
        pass


@pytest.fixture
def hub(monkeypatch):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeHub)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    FakeHub.paths = []
    monkeypatch.setenv("OPENANONYMIZER_MODEL_BASE_URL", f"http://127.0.0.1:{server.server_address[1]}")
    yield FakeHub.paths
    server.shutdown()


@pytest.fixture
def cache(tmp_path, monkeypatch) -> Path:
    for name in ("OPENANONYMIZER_JUDGE_DIR", "OPENANONYMIZER_OFFLINE", "HF_HUB_OFFLINE", "ORT_DYLIB_PATH"):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("OPENANONYMIZER_CACHE_DIR", str(tmp_path / "cache"))
    return tmp_path / "cache"


@pytest.fixture
def runtime(tmp_path, monkeypatch) -> Path:
    """A fake ONNX Runtime library, found as the onnxruntime package's (never loaded here)."""
    library = tmp_path / "libonnxruntime.so"
    library.write_bytes(b"")
    monkeypatch.setattr(_runtime, "package_library", lambda: library)
    return library


def test_the_download_error_is_a_judge_model_error():
    assert issubclass(ModelDownloadError, JudgeModelError)
    assert issubclass(ModelDownloadError, ValueError)
    assert ModelDownloadError.__module__ == "openanonymizer"


def test_a_file_that_fails_its_check_is_deleted_and_reported(cache, hub):
    with pytest.raises(ModelDownloadError, match=r"model_int8\.onnx does not match the published model"):
        download_model()
    assert hub == [f"/openanonymizer/openanonymizer-model/resolve/{REVISION}/model_int8.onnx"]
    files = [p.name for p in cache.rglob("*") if p.is_file()]
    assert files == [".lock"], "neither the file nor a partial file is kept"


def test_the_cache_directory_can_be_given(cache, hub, tmp_path):
    with pytest.raises(ModelDownloadError):
        download_model(tmp_path / "elsewhere")
    assert (tmp_path / "elsewhere" / "judge").is_dir()
    assert not cache.exists()


def test_offline_the_cache_alone_is_used(cache, hub, monkeypatch):
    for name in ("OPENANONYMIZER_OFFLINE", "HF_HUB_OFFLINE"):
        monkeypatch.setenv(name, "1")
        with pytest.raises(JudgeModelError, match="downloading is off") as e:
            download_model()
        assert not isinstance(e.value, ModelDownloadError)
        monkeypatch.delenv(name)
    assert hub == [], "nothing is requested offline"


def test_a_judge_mode_downloads_the_published_model(cache, hub, runtime):
    with pytest.raises(ModelDownloadError):
        Redactor(mode="full")
    assert len(hub) == 1, "one request: the first file fails"


def test_a_judge_mode_offline_needs_the_model_in_the_cache(cache, hub, runtime, monkeypatch):
    monkeypatch.setenv("OPENANONYMIZER_OFFLINE", "1")
    with pytest.raises(JudgeModelError, match="not in the cache"):
        Redactor(mode="full")
    assert hub == []


def test_a_given_model_directory_comes_before_the_cache(cache, hub, runtime, tmp_path, monkeypatch):
    model = tmp_path / "model"
    model.mkdir()
    for name in ("tokenizer.json", "model_int8.onnx"):
        (model / name).write_bytes(b"")
    assert Redactor(mode="full", judge_model=model).mode == "full"
    monkeypatch.setenv("OPENANONYMIZER_JUDGE_DIR", str(model))
    assert Redactor(mode="full").mode == "full"
    monkeypatch.setenv("OPENANONYMIZER_JUDGE_DIR", str(tmp_path / "missing"))
    with pytest.raises(JudgeModelError, match="does not exist"):
        Redactor(mode="full")
    assert hub == [], "the cache is not consulted"


def test_a_missing_runtime_is_reported_before_any_download(cache, hub, monkeypatch):
    monkeypatch.setattr(_runtime, "package_library", lambda: None)
    with pytest.raises(JudgeModelError, match=r"install openanonymizer\[model\]") as e:
        Redactor(mode="full")
    assert not isinstance(e.value, ModelDownloadError)
    assert hub == []


def test_fast_mode_never_touches_the_cache(cache, hub):
    assert Redactor().mode == "fast"
    assert hub == [] and not cache.exists()
