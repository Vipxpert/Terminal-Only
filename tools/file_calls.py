# /llm_harness/tools/file_calls.py
"""Counts what one harness run asks the file system about the project's own folder (opens, looks, listings, writes), in a throwaway project. On a network drive each is a round trip. Linux only: it needs a C compiler for the small library that counts.

python3 tools/file_calls.py <harness program>
"""
import collections, os, re, shutil, subprocess, sys, tempfile

PROG = os.path.abspath(sys.argv[1])
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COUNTER = r"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/stat.h>
#define REAL(ret, name, ...) static ret (*o)(__VA_ARGS__); if (!o) o = dlsym(RTLD_NEXT, #name)
static void note(const char *w, const char *p) {
    REAL(int, open64, const char *, int, ...);
    char b[4400]; int n = snprintf(b, sizeof b, "%s%s %s\n", strncmp(program_invocation_short_name, "llm_harness", 11) ? "git's-" : "", w, p ? p : "");
    int f = o(getenv("FILE_CALLS_LOG"), O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (f >= 0) { if (write(f, b, n) < 0) {} close(f); }
}
int open64(const char *p, int fl, ...) { REAL(int, open64, const char *, int, ...); va_list a; va_start(a, fl); int m = va_arg(a, int); va_end(a); note(fl & (O_WRONLY | O_RDWR) ? "write" : "open", p); return o(p, fl, m); }
int statx(int d, const char *p, int f, unsigned m, struct statx *b) { REAL(int, statx, int, const char *, int, unsigned, struct statx *); if (p && *p) note("look", p); return o(d, p, f, m, b); }
void *opendir(const char *p) { REAL(void *, opendir, const char *); note("list", p); return o(p); }
int rename(const char *a, const char *b) { REAL(int, rename, const char *, const char *); note("rename", b); return o(a, b); }
int unlink(const char *a) { REAL(int, unlink, const char *); note("delete", a); return o(a); }
char *realpath(const char *a, char *b) { REAL(char *, realpath, const char *, char *); note("resolve", a); return o(a, b); }
ssize_t write(int f, const void *b, size_t n) {
    REAL(ssize_t, write, int, const void *, size_t);
    if (f == 1) { char c[61]; size_t k = 0, i = 0; while (i < n && ((const char *)b)[i] == '\n') i++; while (i < n && k < 60 && ((const char *)b)[i] != '\n') c[k++] = ((const char *)b)[i++]; c[k] = 0; if (k) note("print", c); }
    return o(f, b, n);
}
"""


def main():
    base = os.path.realpath(tempfile.mkdtemp(prefix="file-calls-"))
    ws, home, log, lib = (os.path.join(base, n) for n in ("proj", "home", "log", "count.so"))
    os.makedirs(home)
    subprocess.run(["cc", "-shared", "-fPIC", "-x", "c", "-", "-o", lib, "-ldl"], input=COUNTER.encode(), check=True)
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    with open(os.path.join(ws, "a.py"), "w") as f:
        f.write("import os\n")
    os.makedirs(os.path.join(ws, "many"))
    for n in range(100, 140):
        with open(os.path.join(ws, "many", "%d.txt" % n), "w") as f:
            f.write("x\n")
        # Comment (constraint): git reads a file again when it is as new as the index, which no file of a real project is
        os.utime(f.name, (1700000000, 1700000000))
    # Comment: committed, as nearly every file of a real project is
    subprocess.run(["git", "add", "-A"], cwd=ws, check=True)
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "files"], cwd=ws, check=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX", "GIT_"))}
    env.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_SELF=os.path.join(ROOT, "harness.py"), LLM_HARNESS_FETCH="0")

    def run(session, *lines, **more):
        text = "\n".join(["@SESSION %s | t" % session, "@WORKSPACE " + ws] + list(lines)) + "\n"
        return subprocess.run([PROG, "--engine"], input=text, env=dict(env, **more), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60).stdout

    run("dev", "@WORK_MODE solo", "@ROLE developer")
    run("other0", "@ROLE developer")
    run("other0", "@SCOPE t | a.py")
    for n in range(1, 4):
        run("other%d" % n, "@LIST_DIR /")
    # Comment: sessions handed over from another computer, as a project worked on for some weeks has them
    os.makedirs(os.path.join(ws, ".terminal-only", "sessions"), exist_ok=True)
    for n in range(100, 105):
        with open(os.path.join(ws, ".terminal-only", "sessions", "%d.json" % n), "w") as f:
            f.write('{"name": "old%d", "machine": "m", "status": "unclaimed", "aim": "a", "updated_at": 1}' % n)
    run("dev", "@RUN echo first")
    # Comment: a project worked on for a while keeps 200 saved runs
    for n in range(100, 130):
        run_file = os.path.join(ws, ".git", "terminal-only", "runs", "000%d_S-%d.json" % (n, n))
        with open(run_file, "w") as f:
            f.write('{"id": "S-%d", "key": "k%d", "output": "o"}' % (n, n))
    run("other1", "@LIST_DIR /")
    out = run("dev", "@LIST_DIR /", "@RUN echo hi", LD_PRELOAD=lib, FILE_CALLS_LOG=log)
    if "THIS SESSION: dev" not in out:
        print(out[-2000:])
    calls = collections.Counter()
    parts, part = [], collections.Counter()
    with open(log, errors="replace") as f:
        for line in f:
            what, _, path = line.rstrip("\n").partition(" ")
            if what.endswith("print"):
                if what == "print" and part:
                    parts.append((path, part))
                    part = collections.Counter()
                continue
            path = os.path.normpath(os.path.join(ws, path))
            if (path + "/").startswith(ws + "/"):
                call = (what, re.sub(r"\d{3,}|(?<=S-)\d+", "N", os.path.relpath(path, ws)))
                calls[call] += 1
                part[call] += 1
    parts.append(("(the end)", part))
    kinds = collections.Counter()
    for (what, _), n in calls.items():
        kinds[what] += n
    print("one run asked %d times about the project folder: %s" % (sum(kinds.values()), ", ".join("%d %s" % (n, k) for k, n in kinds.most_common())))
    for (what, path), n in calls.most_common(45):
        print("  %4d %-8s %s" % (n, what, path))
    if "--parts" in sys.argv:
        print("\nthe harness's own requests before each line it printed (git's in brackets):")
        for line, part in parts:
            own = [(c, n) for c, n in part.most_common() if not c[0].startswith("git's")]
            print("%4d (%d)  %s" % (sum(n for _, n in own), sum(part.values()) - sum(n for _, n in own), line))
            if sum(n for _, n in own) >= 12:
                for (what, path), n in own[:14]:
                    print("         %3d %-7s %s" % (n, what, path))
    shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
