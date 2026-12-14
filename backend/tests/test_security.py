import ipaddress
import os
import socket
from pathlib import Path
from unittest.mock import MagicMock, patch

import pytest
from starlette.testclient import TestClient

from app import pipeline, security
from app.jobs import store
from app.main import app


# ---------- 1. Validasi Skema (HTTPS) & Kredensial ----------

@pytest.mark.parametrize(
    "invalid_url",
    [
        "http://youtube.com/watch?v=dQw4w9WgXcQ",
        "file:///etc/passwd",
        "ftp://example.com/video.mp4",
        "javascript:alert(1)",
        "gopher://example.com/",
        "data:text/plain;base64,SGVsbG8=",
        "",
        "   ",
        "not-a-url",
    ],
)
def test_reject_non_https_and_invalid_schemes(invalid_url):
    with pytest.raises(security.SecurityValidationError):
        security.validate_video_url(invalid_url)


def test_reject_credentials_in_url():
    with pytest.raises(security.SecurityValidationError, match="kredensial"):
        security.validate_video_url("https://user:pass@www.youtube.com/watch?v=123")


def test_reject_non_standard_port():
    with pytest.raises(security.SecurityValidationError, match="Port"):
        security.validate_video_url("https://www.youtube.com:8443/watch?v=123")


# ---------- 2. SSRF Protection: Private IPs & Localhost ----------

@pytest.mark.parametrize(
    "private_url",
    [
        "https://127.0.0.1/video.mp4",
        "https://127.0.0.2/video.mp4",
        "https://10.0.0.1/video.mp4",
        "https://172.16.0.1/video.mp4",
        "https://172.31.255.254/video.mp4",
        "https://192.168.1.1/video.mp4",
        "https://169.254.169.254/latest/meta-data/",
        "https://0.0.0.0/video.mp4",
        "https://[::1]/video.mp4",
        "https://[fe80::1]/video.mp4",
        "https://[fc00::1]/video.mp4",
        "https://localhost/video.mp4",
        "https://localhost:8765/api/jobs",
    ],
)
def test_reject_private_ips_and_localhost(private_url):
    with pytest.raises(security.SecurityValidationError):
        security.validate_video_url(private_url)


def test_reject_domain_resolving_to_private_ip(monkeypatch):
    monkeypatch.setenv("ALLOWED_DOMAINS", "malicious-domain.com")
    # Simulasikan malicious-domain.com mengarah ke IP privat 127.0.0.1
    fake_addrinfo = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("127.0.0.1", 443))]
    with patch("socket.getaddrinfo", return_value=fake_addrinfo):
        with pytest.raises(security.SecurityValidationError, match="IP privat atau localhost"):
            security.validate_video_url("https://malicious-domain.com/video.mp4")


def test_nat64_addresses_are_judged_by_the_ipv4_inside():
    # 64:ff9b::8efb:9704 = 142.251.151.4 (Google), as a DNS64 resolver answers www.youtube.com.
    assert not security.is_ip_blocked(ipaddress.ip_address("64:ff9b::8efb:9704"))
    assert security.is_ip_blocked(ipaddress.ip_address("64:ff9b::a00:1"))  # 10.0.0.1
    assert security.is_ip_blocked(ipaddress.ip_address("64:ff9b::7f00:1"))  # 127.0.0.1
    assert security.is_ip_blocked(ipaddress.ip_address("64:ff9b::a9fe:a9fe"))  # metadata
    assert security.is_ip_blocked(ipaddress.ip_address("64:ff9b:1::8efb:9704"))  # local-use prefix


def test_allow_youtube_on_a_dns64_network():
    fake_addrinfo = [
        (socket.AF_INET6, socket.SOCK_STREAM, 6, "", ("64:ff9b::8efb:9704", 443, 0, 0)),
        (socket.AF_INET, socket.SOCK_STREAM, 6, "", ("142.251.157.4", 443)),
    ]
    with patch("socket.getaddrinfo", return_value=fake_addrinfo):
        url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        assert security.validate_video_url(url) == url


def test_reject_failed_dns_resolution(monkeypatch):
    monkeypatch.setenv("ALLOWED_DOMAINS", "unreachable-test-domain.com")
    with patch("socket.getaddrinfo", side_effect=socket.gaierror("Name or service not known")):
        with pytest.raises(security.SecurityValidationError, match="resolusi DNS"):
            security.validate_video_url("https://unreachable-test-domain.com/video.mp4")


# ---------- 3. Domain Allowlist & Filtering ----------

@pytest.mark.parametrize(
    "untrusted_url",
    [
        "https://evil.com/video.mp4",
        "https://attacker.org/video.mp4",
        "https://fakeyoutube.com/watch?v=123",
        "https://youtube.com.attacker.com/watch?v=123",
        "https://1.1.1.1/video.mp4",
    ],
)
def test_reject_untrusted_domains(untrusted_url):
    with pytest.raises(security.SecurityValidationError, match="Domain .* tidak diizinkan|Penggunaan alamat IP langsung"):
        security.validate_video_url(untrusted_url)


@pytest.mark.parametrize(
    "valid_url,domain",
    [
        ("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "www.youtube.com"),
        ("https://youtu.be/dQw4w9WgXcQ", "youtu.be"),
        ("https://www.tiktok.com/@user/video/123456", "www.tiktok.com"),
        ("https://vimeo.com/12345678", "vimeo.com"),
    ],
)
def test_allow_verified_domains(valid_url, domain):
    fake_addrinfo = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("93.184.216.34", 443))]
    with patch("socket.getaddrinfo", return_value=fake_addrinfo):
        result = security.validate_video_url(valid_url)
        assert result == valid_url


def test_custom_allowed_domain_via_env(monkeypatch):
    monkeypatch.setenv("ALLOWED_DOMAINS", "my-organization-cdn.com, trusted-partner.org")
    fake_addrinfo = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("93.184.216.34", 443))]
    with patch("socket.getaddrinfo", return_value=fake_addrinfo):
        url = "https://media.my-organization-cdn.com/video.mp4"
        assert security.validate_video_url(url) == url


# ---------- 4. Resource Quotas (Filesize & Duration) ----------

def test_resource_quota_defaults():
    assert security.max_filesize_mb() == 500
    assert security.max_filesize_bytes() == 500 * 1024 * 1024
    assert security.max_duration_minutes() == 45
    assert security.max_duration_seconds() == 45 * 60


def test_resource_quota_custom_env(monkeypatch):
    monkeypatch.setenv("MAX_FILESIZE_MB", "250")
    monkeypatch.setenv("MAX_DURATION_MINUTES", "30")
    assert security.max_filesize_mb() == 250
    assert security.max_filesize_bytes() == 250 * 1024 * 1024
    assert security.max_duration_minutes() == 30
    assert security.max_duration_seconds() == 30 * 60


# ---------- 5. HTTP 400 Bad Request di API Endpoint ----------

def test_api_jobs_rejects_ssrf_and_private_ips():
    client = TestClient(app)

    # 1. AWS metadata link-local via http
    res1 = client.post("/api/jobs", data={"url": "http://169.254.169.254/latest/meta-data/"})
    assert res1.status_code == 400
    assert "https://" in res1.json()["detail"]

    # 2. AWS metadata link-local via https
    res2 = client.post("/api/jobs", data={"url": "https://169.254.169.254/latest/meta-data/"})
    assert res2.status_code == 400
    assert "IP privat" in res2.json()["detail"] or "tidak diizinkan" in res2.json()["detail"]

    # 3. Localhost internal port
    res3 = client.post("/api/jobs", data={"url": "http://localhost:8765/api/jobs"})
    assert res3.status_code == 400
    assert "https://" in res3.json()["detail"]

    # 4. Localhost internal port via https
    res4 = client.post("/api/jobs", data={"url": "https://localhost:8765/api/jobs"})
    assert res4.status_code == 400
    assert "Port" in res4.json()["detail"] or "host lokal" in res4.json()["detail"]

    # 5. Untrusted domain
    res5 = client.post("/api/jobs", data={"url": "https://attacker-domain.org/evil.mp4"})
    assert res5.status_code == 400
    assert "Domain" in res5.json()["detail"]


# ---------- 6. Safe Cancellation pada Durasi & Ukuran Berlebih ----------

def test_prepare_source_cancels_when_duration_exceeds_limit(tmp_path, monkeypatch):
    monkeypatch.setattr(security, "max_duration_seconds", lambda: 1800)  # max 30 menit
    fake_video = tmp_path / "oversized_source.mp4"
    fake_video.write_bytes(b"\x00" * 100)

    job = {"id": "test-job-duration", "name": "test", "options": {}}
    store.jobs[job["id"]] = job

    # Mock media.probe agar mengembalikan durasi 3600 detik (60 menit)
    with patch("app.media.probe", return_value={"duration": 3600, "width": 1920, "height": 1080, "has_audio": True}):
        with pytest.raises(RuntimeError, match="Durasi video .* melebihi batas maksimum"):
            import asyncio
            asyncio.run(pipeline.prepare_source(job, fake_video, None))

    # Pastikan file yang melebihi batas otomatis dihapus secara aman
    assert not fake_video.exists()


def test_download_cleans_up_files_on_error(tmp_path, monkeypatch):
    job_id = "test-job-cleanup"
    job_dir = tmp_path / job_id
    job_dir.mkdir(parents=True, exist_ok=True)
    partial_file = job_dir / "source.mp4.part"
    partial_file.write_bytes(b"garbage partial download")

    monkeypatch.setattr(store, "dir", lambda jid: job_dir)

    # Ketika yt-dlp gagal / dibatalkan
    with patch("yt_dlp.YoutubeDL") as mock_ydl:
        mock_instance = MagicMock()
        mock_instance.__enter__.return_value = mock_instance
        mock_instance.extract_info.side_effect = RuntimeError("Unduhan dibatalkan karena kuota ukuran")
        mock_ydl.return_value = mock_instance

        job = {"id": job_id, "name": "test"}
        with pytest.raises(RuntimeError):
            pipeline._download(job, "https://www.youtube.com/watch?v=dummy", MagicMock())

    # Pastikan file sisa telah dibersihkan
    assert not partial_file.exists()


def test_download_uses_ytdlp_cookies_file_and_cleans_temp_copy(tmp_path, monkeypatch):
    job_dir = tmp_path / "jobs" / "job-cookies"
    job_dir.mkdir(parents=True, exist_ok=True)
    cookies_src = tmp_path / "readonly_cookies.txt"
    cookies_src.write_text("# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tabc\n", encoding="utf-8")
    cookies_src.chmod(0o444)

    monkeypatch.setattr(store, "dir", lambda jid: job_dir)
    monkeypatch.setenv("YTDLP_COOKIES_FILE", str(cookies_src))

    captured_opts = {}

    def fake_ydl(opts):
        captured_opts.update(opts)
        assert Path(opts["cookiefile"]).is_file()
        assert Path(opts["cookiefile"]) != cookies_src
        (job_dir / "source.mp4").write_bytes(b"video")
        mock_inst = MagicMock()
        mock_inst.__enter__.return_value = mock_inst
        mock_inst.extract_info.return_value = {"title": "Sample"}
        return mock_inst

    with patch("yt_dlp.YoutubeDL", side_effect=fake_ydl):
        src = pipeline._download({"id": "job-cookies", "name": "x"}, "https://www.youtube.com/watch?v=dQw4w9WgXcQ", MagicMock())

    assert src == job_dir / "source.mp4"
    assert not Path(captured_opts["cookiefile"]).exists()


def test_download_uses_default_cookies_raw_env_and_browser(tmp_path, monkeypatch):
    data_root = tmp_path / "data"
    jobs_dir = data_root / "jobs"
    job_dir = jobs_dir / "job-1"
    job_dir.mkdir(parents=True, exist_ok=True)

    monkeypatch.setattr(store, "DATA_DIR", jobs_dir)
    monkeypatch.setattr(store, "dir", lambda jid: job_dir)
    monkeypatch.delenv("YTDLP_COOKIES_FILE", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES_FROM_BROWSER", raising=False)

    # 1. Default data/cookies.txt
    default_cookies = data_root / "cookies.txt"
    default_cookies.write_text("# Netscape HTTP Cookie File\n", encoding="utf-8")
    assert pipeline._resolve_ytdlp_cookies_source() == ("file", str(default_cookies))
    assert pipeline.ytdlp_cookies_info()["configured"] is True

    # 2. Base64 YTDLP_COOKIES_B64 fallback when default file is absent
    default_cookies.unlink()
    import base64
    raw_txt = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tb64val\n"
    monkeypatch.setenv("YTDLP_COOKIES_B64", base64.b64encode(raw_txt.encode("utf-8")).decode("ascii"))
    kind, val = pipeline._resolve_ytdlp_cookies_source()
    assert kind == "raw"
    assert "b64val" in val
    assert pipeline.ytdlp_cookies_info()["source"] == "env_b64"
    monkeypatch.delenv("YTDLP_COOKIES_B64", raising=False)

    # 3. Raw YTDLP_COOKIES env fallback when default file is absent
    monkeypatch.setenv("YTDLP_COOKIES", "# Netscape HTTP Cookie File\\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\txyz")
    kind, val = pipeline._resolve_ytdlp_cookies_source()
    assert kind == "raw"
    assert "\n.youtube.com" in val

    # 4. Browser fallback
    monkeypatch.delenv("YTDLP_COOKIES", raising=False)
    monkeypatch.setenv("YTDLP_COOKIES_FROM_BROWSER", "chrome:Default")
    assert pipeline._resolve_ytdlp_cookies_source() == ("browser", "chrome:Default")

    # 5. Mounted cookies/cookies.txt fallback
    monkeypatch.delenv("YTDLP_COOKIES_FROM_BROWSER", raising=False)
    mounted_cookies = tmp_path / "cookies" / "cookies.txt"
    mounted_cookies.parent.mkdir(parents=True, exist_ok=True)
    mounted_cookies.write_text("# Netscape HTTP Cookie File\n", encoding="utf-8")
    monkeypatch.setattr(pipeline, "_default_cookies_paths", lambda: [default_cookies, mounted_cookies])
    assert pipeline._resolve_ytdlp_cookies_source() == ("file", str(mounted_cookies))


def test_decode_b64_cookies_handles_wrapped_quoted_urlsafe_and_bom():
    import base64

    raw_txt = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tb64val\n"
    b64 = base64.b64encode(b"\xef\xbb\xbf" + raw_txt.encode("utf-8")).decode("ascii")

    # Line-wrapped & spaces (e.g. `base64 cookies.txt` without -w0) + surrounding quotes
    wrapped = '"' + "\n".join(b64[i:i + 12] for i in range(0, len(b64), 12)) + ' "'
    decoded = pipeline._decode_b64_cookies(wrapped)
    assert decoded.startswith("# Netscape HTTP Cookie File")
    assert "\ufeff" not in decoded
    assert "b64val" in decoded

    # URL-safe base64 without '=' padding
    urlsafe = base64.urlsafe_b64encode(raw_txt.encode("utf-8")).decode("ascii").rstrip("=")
    assert pipeline._decode_b64_cookies(urlsafe) == raw_txt

    # Invalid non-base64 still raises a clear RuntimeError
    with pytest.raises(RuntimeError, match="YTDLP_COOKIES_B64 tidak valid"):
        pipeline._decode_b64_cookies("# Netscape HTTP Cookie File")


def test_normalize_netscape_cookies_prepends_header_and_rejects_json_or_garbage(tmp_path):
    import base64
    from yt_dlp.cookies import YoutubeDLCookieJar

    # Missing header & leading blank lines + #HttpOnly_ row
    headerless = "\n\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tabc\n"
    normalized = pipeline._normalize_netscape_cookies(headerless)
    assert normalized.startswith("# Netscape HTTP Cookie File\n")

    cookie_path = tmp_path / "cookies.txt"
    cookie_path.write_text(normalized, encoding="utf-8")
    jar = YoutubeDLCookieJar(str(cookie_path))
    jar.load(ignore_discard=True, ignore_expires=True)
    assert len(jar) == 1

    # JSON cookies rejected clearly
    with pytest.raises(RuntimeError, match="JSON"):
        pipeline._normalize_netscape_cookies('[{"name": "SID", "value": "abc"}]')

    # Base64-encoded filename instead of file contents rejected clearly
    b64_filename = base64.b64encode(b"cookies.txt").decode("ascii")
    with pytest.raises(RuntimeError, match="7 kolom"):
        pipeline._decode_b64_cookies(b64_filename)


def test_download_raises_clear_error_on_missing_cookies_file(tmp_path, monkeypatch):
    job_dir = tmp_path / "job-missing-cookies"
    job_dir.mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(store, "dir", lambda jid: job_dir)
    monkeypatch.setenv("YTDLP_COOKIES_FILE", str(tmp_path / "does_not_exist.txt"))

    with pytest.raises(RuntimeError, match="tidak ditemukan"):
        pipeline._download({"id": "job-missing-cookies", "name": "x"}, "https://www.youtube.com/watch?v=qnk33edxpZs", MagicMock())


def test_download_translates_youtube_bot_check_error(tmp_path, monkeypatch):
    job_dir = tmp_path / "job-bot"
    job_dir.mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(store, "DATA_DIR", tmp_path / "data_empty" / "jobs")
    monkeypatch.setattr(store, "dir", lambda jid: job_dir)
    monkeypatch.delenv("YTDLP_COOKIES_FILE", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES_FROM_BROWSER", raising=False)

    bot_err = RuntimeError("ERROR: [youtube] qnk33edxpZs: Sign in to confirm you’re not a bot.")
    with patch("yt_dlp.YoutubeDL") as mock_ydl:
        mock_inst = MagicMock()
        mock_inst.__enter__.return_value = mock_inst
        mock_inst.extract_info.side_effect = bot_err
        mock_ydl.return_value = mock_inst

        with pytest.raises(RuntimeError, match="YTDLP_COOKIES_FILE"):
            pipeline._download({"id": "job-bot", "name": "x"}, "https://www.youtube.com/watch?v=qnk33edxpZs", MagicMock())

        # With cookies already configured, message should indicate expired/rejected cookies
        cookies_src = tmp_path / "cookies.txt"
        cookies_src.write_text("# Netscape HTTP Cookie File\n", encoding="utf-8")
        monkeypatch.setenv("YTDLP_COOKIES_FILE", str(cookies_src))

        with pytest.raises(RuntimeError, match="kedaluwarsa"):
            pipeline._download({"id": "job-bot", "name": "x"}, "https://www.youtube.com/watch?v=qnk33edxpZs", MagicMock())


def test_download_configures_js_runtimes_and_explains_missing_solver(tmp_path, monkeypatch):
    job_dir = tmp_path / "job-js"
    job_dir.mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(store, "DATA_DIR", tmp_path / "data_empty" / "jobs")
    monkeypatch.setattr(store, "dir", lambda jid: job_dir)
    monkeypatch.delenv("YTDLP_COOKIES_FILE", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES_B64", raising=False)
    monkeypatch.delenv("YTDLP_COOKIES_FROM_BROWSER", raising=False)

    monkeypatch.setattr(pipeline.shutil, "which", lambda name: f"/usr/bin/{name}" if name in ("deno", "node") else None)
    captured = {}

    def fake_ydl(opts):
        captured.update(opts)
        (job_dir / "source.mp4").write_bytes(b"video")
        inst = MagicMock()
        inst.__enter__.return_value = inst
        inst.extract_info.return_value = {"title": "OK"}
        return inst

    with patch("yt_dlp.YoutubeDL", side_effect=fake_ydl):
        pipeline._download({"id": "job-js", "name": "x"}, "https://www.youtube.com/watch?v=qEqkqawMFF0", MagicMock())

    assert captured["js_runtimes"] == {"deno": {"path": "/usr/bin/deno"}, "node": {"path": "/usr/bin/node"}}
    assert captured["format"].endswith("/bv*+ba/b")

    # When JS solver is missing and yt-dlp raises format error, surface actionable hint
    monkeypatch.setattr(pipeline, "ytdlp_js_runtime_info", lambda: {"runtimes": [], "has_ejs": False, "ok": False})
    with patch("yt_dlp.YoutubeDL") as mock_ydl:
        inst = MagicMock()
        inst.__enter__.return_value = inst
        inst.extract_info.side_effect = RuntimeError("ERROR: [youtube] qEqkqawMFF0: Requested format is not available.")
        mock_ydl.return_value = inst

        with pytest.raises(RuntimeError, match="solver JS yt-dlp belum lengkap"):
            pipeline._download({"id": "job-js", "name": "x"}, "https://www.youtube.com/watch?v=qEqkqawMFF0", MagicMock())
