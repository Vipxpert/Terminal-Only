# /llm_harness/tests/install_cbm_test.py
"""Background CBM step test (Windows): install_cbm.ps1, as run.cmd starts it, always leaves cbm.done in the folder it is given, and its cbm.log says what it did with CBM (checked, skipped offline, updated or installed)."""
import os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    if os.name != "nt" or not shutil.which("powershell"):
        print("SKIP install_cbm.ps1 needs Windows PowerShell")
        return
    d = tempfile.mkdtemp(prefix="harness-cbm-")
    p = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(ROOT, "install_cbm.ps1"), d], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    raw = open(os.path.join(d, "cbm.log"), "rb").read() if os.path.isfile(os.path.join(d, "cbm.log")) else b""
    log = raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8", "replace")
    done = os.path.isfile(os.path.join(d, "cbm.done"))
    ok1 = done
    ok2 = "CBM:" in log or "CBM installation" in log or "CBM installer" in log
    print("%s install_cbm.ps1 leaves cbm.done when it finishes" % ("PASS" if ok1 else "FAIL"))
    print("%s its cbm.log says what it did with CBM" % ("PASS" if ok2 else "FAIL"))
    print("    cbm.log: " + (log.strip().replace("\n", " | ")[:400] or "(empty)") + ((" | powershell said: " + p.stdout.decode("utf-8", "replace")[-400:]) if not (ok1 and ok2) else ""))
    sys.exit(0 if ok1 and ok2 else 1)


if __name__ == "__main__":
    main()
