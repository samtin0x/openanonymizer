"""Write a name list (build_given.py's output) into `given` of crates/openanonymizer-core/rules/names.toml: folded
(lower case, no accents), one form per name, sorted, wrapped. Hyphenated names are left out (the engine reads a
hyphenated given name as a name when each part is one), and so is "real" ("Real Madrid", "Real Decreto").

Usage (from the repository root): python3 -I tools/names/set_given.py LIST.txt
"""
import re, sys, textwrap, unicodedata
fold = lambda s: "".join(c for c in unicodedata.normalize("NFD", s.lower()) if unicodedata.category(c) != "Mn")
names = sorted({fold(n) for n in open(sys.argv[1]).read().split() if "-" not in n} - {"real"})
p = "crates/openanonymizer-core/rules/names.toml"
s = open(p).read()
block = "\n".join(textwrap.wrap(" ".join(names), 118, break_on_hyphens=False))
s = re.sub(r"given = '''\n.*?\n'''", lambda m: "given = '''\n" + block + "\n'''", s, flags=re.S)
open(p, "w").write(s)
print(len(names))
