package openanonymizer

import (
	"bufio"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"testing"
	"unicode/utf8"
)

// Every value below is synthetic (computed check digits, example.org addresses).
const dni = "48213067F"

type match struct {
	Start       int    `json:"start"`
	End         int    `json:"end"`
	ByteStart   int    `json:"byte_start"`
	ByteEnd     int    `json:"byte_end"`
	Type        string `json:"type"`
	Value       string `json:"value"`
	Reason      string `json:"reason"`
	Placeholder string `json:"placeholder"`
}

type result struct {
	Text    string  `json:"text"`
	Matches []match `json:"matches"`
}

func redact(t *testing.T, r *Redactor, text string) result {
	t.Helper()
	out, err := r.RedactJSON(text)
	if err != nil {
		t.Fatalf("RedactJSON(%q): %v", text, err)
	}
	var res result
	if err := json.Unmarshal([]byte(out), &res); err != nil {
		t.Fatalf("bad JSON %q: %v", out, err)
	}
	return res
}

// smoke reads the shared smoke texts and the JSON every binding must return for them. They live next to the
// module in the repository (bindings/smoke), not in the published module, so the tests that need them are
// skipped when they are absent.
func smoke(t *testing.T) ([]string, []string) {
	t.Helper()
	dir := filepath.Join("..", "smoke")
	raw, err := os.ReadFile(filepath.Join(dir, "texts.json"))
	if errors.Is(err, fs.ErrNotExist) {
		t.Skipf("no smoke texts at %s (outside the repository)", dir)
	}
	if err != nil {
		t.Fatal(err)
	}
	var texts []string
	if err := json.Unmarshal(raw, &texts); err != nil {
		t.Fatal(err)
	}
	f, err := os.Open(filepath.Join(dir, "expected.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var expected []string
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		expected = append(expected, sc.Text())
	}
	if err := sc.Err(); err != nil {
		t.Fatal(err)
	}
	if len(texts) != len(expected) {
		t.Fatalf("%d texts, %d expected lines", len(texts), len(expected))
	}
	return texts, expected
}

func TestRedactJSON(t *testing.T) {
	res := redact(t, New(), "Write to ana.example@example.org")
	if res.Text != "Write to <EMAIL_1>" || len(res.Matches) != 1 || res.Matches[0].Type != "EMAIL" {
		t.Fatalf("unexpected result %+v", res)
	}
}

func TestSmokeTexts(t *testing.T) {
	texts, expected := smoke(t)
	r := New()
	defer r.Close()
	for i, text := range texts {
		got, err := r.RedactJSON(text)
		if err != nil {
			t.Fatal(err)
		}
		if got != expected[i] {
			t.Errorf("text %d differs:\n got %s\nwant %s", i, got, expected[i])
		}
	}
}

func TestOffsets(t *testing.T) {
	text := "\U0001F600 café DNI " + dni
	res := redact(t, New(), text)
	if len(res.Matches) != 1 {
		t.Fatalf("want one match, got %+v", res.Matches)
	}
	m := res.Matches[0]
	// Go strings are UTF-8 bytes: the byte offsets slice the input directly
	if got := text[m.ByteStart:m.ByteEnd]; got != dni {
		t.Errorf("byte slice %q, want %q", got, dni)
	}
	// start/end count code points
	if got := utf8.RuneCountInString(text[:m.ByteStart]); got != m.Start {
		t.Errorf("start %d, want %d code points", m.Start, got)
	}
	if res.Text != "\U0001F600 café DNI <ES_DNI_1>" || m.Placeholder != "<ES_DNI_1>" || m.Reason != "checksum" {
		t.Errorf("unexpected result %+v", res)
	}
}

func TestEmptyAndPlainText(t *testing.T) {
	r := New()
	for _, text := range []string{"", "abcd", "nothing to see here"} {
		res := redact(t, r, text)
		if res.Text != text || len(res.Matches) != 0 {
			t.Errorf("%q: unexpected result %+v", text, res)
		}
	}
}

// The text is passed with its length, so an embedded NUL byte does not truncate it.
func TestEmbeddedNUL(t *testing.T) {
	res := redact(t, New(), "a\x00b mail ana.example@example.org")
	if res.Text != "a\x00b mail <EMAIL_1>" || len(res.Matches) != 1 {
		t.Fatalf("unexpected result %+v", res)
	}
}

func TestInvalidUTF8(t *testing.T) {
	for _, text := range []string{"bad \xff byte", "\xc3", "ok then \xed\xa0\x80 (a UTF-8 surrogate)"} {
		out, err := New().RedactJSON(text)
		if !errors.Is(err, ErrInvalidUTF8) || out != "" {
			t.Errorf("%q: want ErrInvalidUTF8 and no output, got %q, %v", text, out, err)
		}
	}
}

func TestNilAndClosed(t *testing.T) {
	var zero Redactor
	if _, err := zero.RedactJSON("x"); err != ErrNilRedactor {
		t.Fatalf("zero value: want ErrNilRedactor, got %v", err)
	}
	var nilPtr *Redactor
	if _, err := nilPtr.RedactJSON("x"); err != ErrNilRedactor {
		t.Fatalf("nil pointer: want ErrNilRedactor, got %v", err)
	}
	nilPtr.Close() // must not panic
	r := New()
	if _, err := r.RedactJSON("mail ana.example@example.org"); err != nil {
		t.Fatal(err)
	}
	r.Close()
	r.Close()
	if _, err := r.RedactJSON("x"); err != ErrNilRedactor {
		t.Fatalf("closed: want ErrNilRedactor, got %v", err)
	}
}

func TestErrorsAreDistinct(t *testing.T) {
	errs := []error{
		ErrInvalidUTF8, ErrNilRedactor, ErrInternal, ErrInvalidRequest, ErrInputTooLarge, ErrIncomplete,
		ErrInvalidOption, ErrNoRandom,
	}
	for i, a := range errs {
		if !strings.HasPrefix(a.Error(), "openanonymizer: ") {
			t.Errorf("%q has no package prefix", a)
		}
		for j, b := range errs {
			if (i == j) != errors.Is(a, b) {
				t.Errorf("errors.Is(%v, %v) = %v", a, b, errors.Is(a, b))
			}
		}
	}
}

func TestMaxInputBytes(t *testing.T) {
	r := NewWithOptions(Options{MaxInputBytes: 16})
	defer r.Close()
	fits := "DNI " + dni + " \u00e9" // 16 UTF-8 bytes
	if res := redact(t, r, fits); len(res.Matches) != 1 || res.Matches[0].Type != "ES_DNI" {
		t.Fatalf("unexpected result %+v", res)
	}
	if out, err := r.RedactJSON(fits + "!"); !errors.Is(err, ErrInputTooLarge) || out != "" {
		t.Errorf("want ErrInputTooLarge and no output, got %q, %v", out, err)
	}
	if _, err := r.RedactMessagesJSON(`[{"role": "user", "content": "x"}]`); !errors.Is(err, ErrInputTooLarge) {
		t.Errorf("chat request: want ErrInputTooLarge, got %v", err)
	}
	// the size is checked before the UTF-8
	if _, err := r.RedactJSON(strings.Repeat("\xff", 17)); !errors.Is(err, ErrInputTooLarge) {
		t.Errorf("oversized invalid UTF-8: want ErrInputTooLarge, got %v", err)
	}
	// the zero value of a field is its default
	big := strings.Repeat("a", 1<<20)
	if _, err := NewWithOptions(Options{}).RedactJSON(big); err != nil {
		t.Errorf("1 MiB under the default limit: %v", err)
	}
	if DefaultMaxInputBytes != 10<<20 {
		t.Errorf("DefaultMaxInputBytes = %d", DefaultMaxInputBytes)
	}
}

func TestLimitPolicy(t *testing.T) {
	for _, p := range []LimitPolicy{LimitMask, LimitRefuse, LimitReport} {
		r := NewWithOptions(Options{LimitPolicy: p})
		out, err := r.RedactJSON("DNI " + dni)
		if err != nil {
			t.Fatalf("policy %d: %v", p, err)
		}
		var res struct {
			Complete bool `json:"complete"`
		}
		if err := json.Unmarshal([]byte(out), &res); err != nil || !res.Complete {
			t.Errorf("policy %d: want complete, got %s (%v)", p, out, err)
		}
		r.Close()
	}
	if _, err := NewWithOptions(Options{LimitPolicy: 7}).RedactJSON("x"); err != ErrNilRedactor {
		t.Errorf("unknown policy: want ErrNilRedactor, got %v", err)
	}
}

type chatResult struct {
	Messages []struct {
		Role    string          `json:"role"`
		Content json.RawMessage `json:"content"`
	} `json:"messages"`
	Findings []struct {
		Message     int    `json:"message"`
		Part        *int   `json:"part"`
		Start       int    `json:"start"`
		End         int    `json:"end"`
		Placeholder string `json:"placeholder"`
	} `json:"findings"`
	Placeholders map[string]struct {
		Type  string `json:"type"`
		Value string `json:"value"`
	} `json:"placeholders"`
	Texts int `json:"texts"`
}

func TestRedactMessagesJSON(t *testing.T) {
	r := New()
	defer r.Close()
	req := `[{"role": "user", "content": "DNI 4821"}, {"role": "assistant", "content": "go on"},
		{"role": "user", "content": [{"type": "text", "text": "3067F, mail ana.example@example.org"}]},
		{"role": "assistant", "content": "noted ana.example@example.org"}]`
	out, err := r.RedactMessagesJSON(req)
	if err != nil {
		t.Fatal(err)
	}
	var res chatResult
	if err := json.Unmarshal([]byte(out), &res); err != nil {
		t.Fatalf("bad JSON %q: %v", out, err)
	}
	want := []string{`"DNI <ES_DNI_1>"`, `"go on"`, `[{"type":"text","text":"<ES_DNI_CONT_1>, mail <EMAIL_1>"}]`,
		`"noted <EMAIL_1>"`}
	for i, w := range want {
		if got := string(res.Messages[i].Content); got != w {
			t.Errorf("message %d: got %s, want %s", i, got, w)
		}
	}
	if len(res.Findings) != 4 || res.Findings[0].Part != nil || res.Findings[1].Part == nil || *res.Findings[1].Part != 0 {
		t.Errorf("unexpected findings %+v", res.Findings)
	}
	if e := res.Placeholders["<ES_DNI_CONT_1>"]; e.Type != "ES_DNI_CONT" || e.Value != dni || res.Texts != 4 {
		t.Errorf("unexpected placeholders %+v / texts %d", res.Placeholders, res.Texts)
	}
}

func TestRedactMessagesJSONErrors(t *testing.T) {
	r := New()
	defer r.Close()
	for _, req := range []string{"", "{}", "[1]", `[{"role": "user"`} {
		if out, err := r.RedactMessagesJSON(req); !errors.Is(err, ErrInvalidRequest) || out != "" {
			t.Errorf("%q: want ErrInvalidRequest, got %q, %v", req, out, err)
		}
	}
	if _, err := r.RedactMessagesJSON("[\xff]"); !errors.Is(err, ErrInvalidUTF8) {
		t.Errorf("want ErrInvalidUTF8, got %v", err)
	}
	var closed Redactor
	if _, err := closed.RedactMessagesJSON("[]"); err != ErrNilRedactor {
		t.Errorf("zero value: want ErrNilRedactor, got %v", err)
	}
}

func TestConcurrent(t *testing.T) {
	r := New()
	var wg sync.WaitGroup
	outs := make([]string, 8)
	for i := range outs {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			outs[i], _ = r.RedactJSON("Mi DNI es 12345678Z")
		}(i)
	}
	wg.Wait()
	for _, o := range outs {
		if o != outs[0] || !strings.Contains(o, "ES_DNI") {
			t.Fatalf("inconsistent output %q vs %q", o, outs[0])
		}
	}
}

// One shared Redactor, many goroutines, interleaved texts: each result equals the expected one.
func TestConcurrentSmokeTexts(t *testing.T) {
	texts, expected := smoke(t)
	r := New()
	defer r.Close()
	workers := 4 * runtime.GOMAXPROCS(0)
	var wg sync.WaitGroup
	errs := make(chan error, workers)
	for w := 0; w < workers; w++ {
		wg.Add(1)
		go func(w int) {
			defer wg.Done()
			for k := range texts {
				i := (k + w) % len(texts)
				got, err := r.RedactJSON(texts[i])
				if err != nil {
					errs <- err
					return
				}
				if got != expected[i] {
					errs <- fmt.Errorf("worker %d, text %d: got %s", w, i, got)
					return
				}
			}
		}(w)
	}
	wg.Wait()
	close(errs)
	for err := range errs {
		t.Error(err)
	}
}

// Redactors are independent handles: closing one leaves the others usable.
func TestManyRedactors(t *testing.T) {
	rs := make([]*Redactor, 16)
	for i := range rs {
		rs[i] = New()
	}
	for i, r := range rs {
		if i%2 == 0 {
			r.Close()
		}
	}
	for i, r := range rs {
		_, err := r.RedactJSON("DNI " + dni)
		if closed := i%2 == 0; closed != (err == ErrNilRedactor) {
			t.Errorf("redactor %d (closed %v): err %v", i, closed, err)
		}
		r.Close()
	}
}

func TestJudgeModesNeedTheirModel(t *testing.T) {
	t.Setenv("OPENANONYMIZER_JUDGE_DIR", "")
	// no published model in an empty cache, and no download
	t.Setenv("OPENANONYMIZER_CACHE_DIR", t.TempDir())
	t.Setenv("OPENANONYMIZER_OFFLINE", "1")
	for _, m := range []Mode{ModeFull} {
		if _, err := Open(Options{Mode: m}); err != ErrJudgeModel {
			t.Errorf("mode %d without a model: got %v, want ErrJudgeModel", m, err)
		}
		if _, err := Open(Options{Mode: m, JudgeModel: "/nonexistent/judge/model"}); err != ErrJudgeModel {
			t.Errorf("mode %d with a missing model: got %v, want ErrJudgeModel", m, err)
		}
		if _, err := NewWithOptions(Options{Mode: m}).RedactJSON("x"); err != ErrNilRedactor {
			t.Errorf("NewWithOptions in mode %d without a model: got %v, want ErrNilRedactor", m, err)
		}
	}
	for _, m := range []Mode{1, 7} {
		if _, err := Open(Options{Mode: m}); err != ErrInvalidMode {
			t.Errorf("mode %d (1: the former ModeBalanced): got %v, want ErrInvalidMode", m, err)
		}
	}
	r, err := Open(Options{Mode: ModeFast})
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()
	if _, err := r.RedactJSON("DNI 48213067F"); err != nil {
		t.Error(err)
	}
}

func TestDownloadModelErrors(t *testing.T) {
	if !errors.Is(ErrModelDownload, ErrJudgeModel) || errors.Is(ErrJudgeModel, ErrModelDownload) {
		t.Error("ErrModelDownload is an ErrJudgeModel, not the reverse")
	}
	// a cache that cannot be written: nothing is requested
	file := filepath.Join(t.TempDir(), "file")
	if err := os.WriteFile(file, []byte("not a directory"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := DownloadModel(filepath.Join(file, "cache")); err != ErrModelDownload {
		t.Errorf("an unwritable cache: got %v, want ErrModelDownload", err)
	}
	t.Setenv("OPENANONYMIZER_CACHE_DIR", t.TempDir())
	t.Setenv("OPENANONYMIZER_OFFLINE", "1")
	if _, err := DownloadModel(""); err != ErrJudgeModel {
		t.Errorf("offline without the model: got %v, want ErrJudgeModel", err)
	}
}

func TestVersion(t *testing.T) {
	v := Version()
	if v == "" || strings.Count(v, ".") < 2 {
		t.Fatalf("unexpected version %q", v)
	}
}

func ExampleRedactor_RedactJSON() {
	r := New()
	defer r.Close()
	out, err := r.RedactJSON("Write to ana.example@example.org")
	if err != nil {
		panic(err)
	}
	fmt.Println(out)
	// Output: {"text":"Write to <EMAIL_1>","matches":[{"start":9,"end":32,"byte_start":9,"byte_end":32,"type":"EMAIL","value":"ana.example@example.org","reason":"pattern","placeholder":"<EMAIL_1>"}],"complete":true}
}

func ExampleRedactor_RedactMessagesJSON() {
	r := New()
	defer r.Close()
	out, err := r.RedactMessagesJSON(`[{"role": "user", "content": "my DNI is 4821"}, {"role": "user", "content": "3067F"}]`)
	if err != nil {
		panic(err)
	}
	fmt.Println(out)
	// Output: {"messages":[{"role":"user","content":"my DNI is <ES_DNI_1>"},{"role":"user","content":"<ES_DNI_CONT_1>"}],"findings":[{"message":0,"part":null,"start":10,"end":14,"byte_start":10,"byte_end":14,"placeholder":"<ES_DNI_1>"},{"message":1,"part":null,"start":0,"end":5,"byte_start":0,"byte_end":5,"placeholder":"<ES_DNI_CONT_1>"}],"placeholders":{"<ES_DNI_1>":{"type":"ES_DNI","value":"48213067F"},"<ES_DNI_CONT_1>":{"type":"ES_DNI_CONT","value":"48213067F"}},"texts":2,"complete":true}
}

func BenchmarkRedactJSON(b *testing.B) {
	r := New()
	defer r.Close()
	text := "Mi DNI es " + dni + ", mail ana.example@example.org"
	if _, err := r.RedactJSON(text); err != nil {
		b.Fatal(err)
	}
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		if _, err := r.RedactJSON(text); err != nil {
			b.Fatal(err)
		}
	}
}

const placeholderKey = "a synthetic placeholder key"

// keyedTag is the keyed placeholder of (kind, value) with the given number of hex digits.
func keyedTag(kind, value string, digits int) string {
	mac := hmac.New(sha256.New, []byte(placeholderKey))
	mac.Write([]byte(kind + "\x1f" + value))
	return "<" + kind + "_" + hex.EncodeToString(mac.Sum(nil))[:digits] + ">"
}

func TestKeyedPlaceholders(t *testing.T) {
	r := NewWithOptions(Options{PlaceholderKey: []byte(placeholderKey)})
	defer r.Close()
	res := redact(t, r, "DNI "+dni+", mail ana.example@example.org, again "+dni)
	tag, email := keyedTag("ES_DNI", dni, 12), keyedTag("EMAIL", "ana.example@example.org", 12)
	if want := "DNI " + tag + ", mail " + email + ", again " + tag; res.Text != want {
		t.Errorf("got %q, want %q", res.Text, want)
	}
	short := NewWithOptions(Options{PlaceholderKey: []byte(placeholderKey), PlaceholderLength: 8})
	defer short.Close()
	if got := redact(t, short, "DNI "+dni).Text; got != "DNI "+keyedTag("ES_DNI", dni, 8) {
		t.Errorf("length 8: got %q", got)
	}
	again := NewWithOptions(Options{PlaceholderKey: []byte(placeholderKey), MaxInputBytes: 64})
	defer again.Close()
	if got := redact(t, again, "DNI "+dni).Text; got != "DNI "+tag {
		t.Errorf("a separate redactor: got %q", got)
	}
	if _, err := again.RedactJSON(strings.Repeat("x", 65)); !errors.Is(err, ErrInputTooLarge) {
		t.Errorf("the other options are kept: got %v", err)
	}
	out, err := r.RedactMessagesJSON(`[{"role": "user", "content": "mail ana.example@example.org"}]`)
	if err != nil || !strings.Contains(out, `"content":"mail `+email+`"`) {
		t.Errorf("chat: %v %s", err, out)
	}
}

func TestKeyedSmokeTexts(t *testing.T) {
	texts, _ := smoke(t)
	key, err := os.ReadFile(filepath.Join("..", "smoke", "placeholder.key"))
	if err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(filepath.Join("..", "smoke", "expected_keyed.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	expected := strings.Split(strings.TrimSuffix(string(raw), "\n"), "\n")
	r := NewWithOptions(Options{PlaceholderKey: key})
	defer r.Close()
	for i, text := range texts {
		if got, err := r.RedactJSON(text); err != nil || got != expected[i] {
			t.Errorf("text %d: %v\n got %s\nwant %s", i, err, got, expected[i])
		}
	}
}

func TestPlaceholderLengthOutOfRange(t *testing.T) {
	for _, n := range []int{-12, 1, 7, 17, 64} {
		r := NewWithOptions(Options{PlaceholderKey: []byte(placeholderKey), PlaceholderLength: n})
		if _, err := r.RedactJSON("DNI " + dni); !errors.Is(err, ErrNilRedactor) {
			t.Errorf("length %d: got %v, want ErrNilRedactor", n, err)
		}
		r.Close()
	}
	r := NewWithOptions(Options{PlaceholderKey: []byte{}, PlaceholderLength: 99})
	defer r.Close()
	if got := redact(t, r, "DNI "+dni).Text; got != "DNI <ES_DNI_1>" {
		t.Errorf("an empty key numbers placeholders and ignores the length: got %q", got)
	}
}

func TestPersonFinders(t *testing.T) {
	record := "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension"
	kinds := func(o Options) []string {
		r, err := Open(o)
		if err != nil {
			t.Fatalf("Open(%+v): %v", o, err)
		}
		defer r.Close()
		var out []string
		for _, m := range redact(t, r, record).Matches {
			out = append(out, m.Type)
		}
		return out
	}
	if got := fmt.Sprint(kinds(Options{})); got != "[PERSON]" {
		t.Fatalf("default: %s", got)
	}
	if got := fmt.Sprint(kinds(Options{Quasi: true, Special: true})); got != "[PERSON QUASI_AGE SPECIAL_HEALTH]" {
		t.Fatalf("quasi and special: %s", got)
	}
	if got := kinds(Options{NoNames: true}); len(got) != 0 {
		t.Fatalf("no names: %v", got)
	}
	company := func(o Options) []string {
		r, err := Open(o)
		if err != nil {
			t.Fatalf("Open(%+v): %v", o, err)
		}
		defer r.Close()
		var out []string
		for _, m := range redact(t, r, "Talleres Pérez S.L. y Marta").Matches {
			out = append(out, m.Type)
		}
		return out
	}
	// organisations are always found, whatever the categories
	if got := fmt.Sprint(company(Options{})); got != "[ORGANIZATION]" {
		t.Fatalf("default: %s", got)
	}
	if got := fmt.Sprint(company(Options{NoNames: true, Quasi: true, Special: true})); got != "[ORGANIZATION]" {
		t.Fatalf("no names, quasi and special: %s", got)
	}
}

func TestSurrogateSmokeTexts(t *testing.T) {
	texts, _ := smoke(t)
	key, err := os.ReadFile(filepath.Join("..", "smoke", "placeholder.key"))
	if err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(filepath.Join("..", "smoke", "expected_surrogate.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	expected := strings.Split(strings.TrimSuffix(string(raw), "\n"), "\n")
	r, err := Open(Options{PlaceholderKey: key, Replace: ReplaceSurrogate})
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()
	for i, text := range texts {
		if got, err := r.RedactJSON(text); err != nil || got != expected[i] {
			t.Errorf("text %d: %v\n got %s\nwant %s", i, err, got, expected[i])
		}
	}
}

func TestSurrogateRelease(t *testing.T) {
	r, err := Open(Options{Replace: ReplaceSurrogate, SurrogateProfile: SurrogateValid})
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()
	release, mapping, err := r.RedactReleaseJSON("DNI " + dni)
	if err != nil || strings.Contains(release, dni) || !strings.Contains(mapping, dni) {
		t.Fatalf("release: %v\n%s\n%s", err, release, mapping)
	}
	var rel struct {
		Replace string `json:"replace"`
		Profile string `json:"surrogate_profile"`
	}
	if err := json.Unmarshal([]byte(release), &rel); err != nil || rel.Replace != "surrogate" || rel.Profile != "valid" {
		t.Errorf("release options: %v %+v", err, rel)
	}
	manifest, err := r.Manifest([]string{release})
	if err != nil || !strings.Contains(manifest, `"ES_DNI":{"action":"surrogate"`) || strings.Contains(manifest, dni) {
		t.Errorf("manifest: %v %s", err, manifest)
	}
	if _, err := r.Manifest([]string{"{}"}); !errors.Is(err, ErrInvalidRequest) {
		t.Errorf("bad results: %v", err)
	}
}

func TestReplaceOptions(t *testing.T) {
	if _, err := Open(Options{Replace: ReplaceKeyed}); !errors.Is(err, ErrInvalidOption) {
		t.Errorf("keyed without a key: %v", err)
	}
	if _, err := Open(Options{Replace: 7}); !errors.Is(err, ErrInvalidOption) {
		t.Errorf("unknown replace: %v", err)
	}
	if _, err := Open(Options{SurrogateProfile: 7}); !errors.Is(err, ErrInvalidOption) {
		t.Errorf("unknown profile: %v", err)
	}
	r, err := Open(Options{PlaceholderKey: []byte(placeholderKey), Replace: ReplaceSurrogate})
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()
	a, _ := r.RedactJSON("DNI " + dni)
	b, _ := r.RedactJSON("DNI " + dni)
	if a != b || strings.Contains(a, `"text":"DNI `+dni) || !strings.Contains(a, `"replacement"`) {
		t.Errorf("keyed surrogates: %s / %s", a, b)
	}
	k, err := Open(Options{PlaceholderKey: []byte(placeholderKey), SurrogateProfile: SurrogateValid})
	if err != nil {
		t.Fatal(err)
	}
	defer k.Close()
	if out, _ := k.RedactJSON("DNI " + dni); !strings.Contains(out, `"text":"DNI <ES_DNI_`) || strings.Contains(out, "_1>") {
		t.Errorf("a key and a profile alone keep keyed placeholders: %s", out)
	}
}

func TestNamesModel(t *testing.T) {
	var zero Options
	if zero.NamesModel != NamesModelAuto {
		t.Fatalf("the zero value is %d, not NamesModelAuto", zero.NamesModel)
	}
	record := "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension"
	// ModeFast never runs the name tagger, so each setting leaves the rules' names as they are
	for _, m := range []NamesModel{NamesModelOff, NamesModelAuto, NamesModelAlways} {
		r, err := Open(Options{NamesModel: m, Quasi: true})
		if err != nil {
			t.Fatalf("NamesModel %d: %v", m, err)
		}
		var got []string
		for _, x := range redact(t, r, record).Matches {
			got = append(got, x.Type)
		}
		if fmt.Sprint(got) != "[PERSON QUASI_AGE]" {
			t.Errorf("NamesModel %d: %v", m, got)
		}
		r.Close()
	}
	for _, m := range []NamesModel{3, 99, -1} {
		if _, err := Open(Options{NamesModel: m}); err != ErrNilRedactor {
			t.Errorf("NamesModel %d: want ErrNilRedactor, got %v", m, err)
		}
	}
}
