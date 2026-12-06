// Package openanonymizer wraps the OpenAnonymizer Rust engine through its C ABI (bindings/c).
//
// It links the static library target/release/libopenanonymizer.a, built with
//
//	cargo build --release -p openanonymizer-c
//
// from the repository root. A Redactor is immutable and safe for concurrent use.
package openanonymizer

/*
#cgo CFLAGS: -I${SRCDIR}/include
#cgo darwin,amd64 LDFLAGS: ${SRCDIR}/lib/darwin_amd64/libopenanonymizer.a -lm
#cgo darwin,arm64 LDFLAGS: ${SRCDIR}/lib/darwin_arm64/libopenanonymizer.a -lm
#cgo linux,amd64 LDFLAGS: ${SRCDIR}/lib/linux_amd64/libopenanonymizer.a -lm
#cgo linux,arm64 LDFLAGS: ${SRCDIR}/lib/linux_arm64/libopenanonymizer.a -lm
#cgo darwin LDFLAGS: -framework CoreFoundation -framework Security
#cgo linux LDFLAGS: -lgcc_s -lutil -lrt -lpthread -ldl
#include <stdlib.h>
#include "openanonymizer.h"
*/
import "C"

import (
	"errors"
	"fmt"
	"math"
	"runtime"
	"strings"
	"unsafe"
)

var (
	// ErrInvalidUTF8 is returned when the input text is not valid UTF-8.
	ErrInvalidUTF8 = errors.New("openanonymizer: input is not valid UTF-8")
	// ErrNilRedactor is returned by a Redactor that was not made by New, or was closed.
	ErrNilRedactor = errors.New("openanonymizer: nil or closed redactor")
	// ErrInternal is returned when the engine fails internally; the Redactor stays usable.
	ErrInternal = errors.New("openanonymizer: internal engine error")
	// ErrInvalidRequest is returned when a chat request is not a JSON array of message objects, or a result given
	// to Manifest is not a result of this engine.
	ErrInvalidRequest = errors.New("openanonymizer: invalid request: not a chat request or an engine result")
	// ErrInputTooLarge is returned when the input is longer than Options.MaxInputBytes; nothing was analysed.
	ErrInputTooLarge = errors.New("openanonymizer: input is larger than the redactor's MaxInputBytes")
	// ErrIncomplete is returned under LimitRefuse when a rule reached its step limit and the scan stopped early.
	ErrIncomplete = errors.New("openanonymizer: incomplete scan, a rule reached its step limit")
	// ErrJudgeModel is returned by Open in ModeFull without a usable judge model: its directory
	// or files are missing, or the published model is not in the cache and downloading is off
	// (OPENANONYMIZER_OFFLINE).
	ErrJudgeModel = errors.New("openanonymizer: no usable judge model for full mode")
	// ErrModelDownload is returned by Open and DownloadModel when the published judge model cannot be downloaded
	// into the cache, or a downloaded file does not match its published SHA-256 and size (it is deleted).
	// errors.Is(ErrModelDownload, ErrJudgeModel) holds.
	ErrModelDownload = fmt.Errorf("openanonymizer: the judge model could not be downloaded or failed its check: %w",
		ErrJudgeModel)
	// ErrJudge is returned when the judge model fails to load or to score a text.
	ErrJudge = errors.New("openanonymizer: the judge model failed")
	// ErrInvalidMode is returned by Open for a Mode other than ModeFast and ModeFull (1, the former
	// ModeBalanced, included: it is ModeFull now).
	ErrInvalidMode = errors.New("openanonymizer: unknown mode")
	// ErrInvalidOption is returned by Open for an unknown Replace or SurrogateProfile, or ReplaceKeyed without a
	// PlaceholderKey, and by Manifest for results that are not this package's JSON results.
	ErrInvalidOption = errors.New("openanonymizer: invalid replacement options or results")
	// ErrNoRandom is returned when surrogates without a PlaceholderKey find no random source.
	ErrNoRandom = errors.New("openanonymizer: no random source for the key of surrogates")
)

// Replace says what a match is replaced by.
type Replace int32

const (
	// ReplacePlaceholder numbers placeholders, <TYPE_n> (the default without a PlaceholderKey).
	ReplacePlaceholder Replace = C.OPENANONYMIZER_REPLACE_PLACEHOLDER
	// ReplaceKeyed names placeholders by the key, <TYPE_hex> (the default with a PlaceholderKey).
	ReplaceKeyed Replace = C.OPENANONYMIZER_REPLACE_KEYED
	// ReplaceSurrogate replaces each value of a type with a surrogate rule by a fake value of the same type,
	// country and layout, and every other type by a placeholder.
	ReplaceSurrogate Replace = C.OPENANONYMIZER_REPLACE_SURROGATE
)

// SurrogateProfile says how much a surrogate keeps.
type SurrogateProfile int32

const (
	// SurrogateInvalid keeps the layout but makes values deliberately invalid (the default; formerly
	// SurrogateStrict, the same value).
	SurrogateInvalid SurrogateProfile = C.OPENANONYMIZER_SURROGATE_INVALID
	// SurrogateValid makes valid values, which may be a real person's (formerly SurrogateUtility, the same value).
	SurrogateValid SurrogateProfile = C.OPENANONYMIZER_SURROGATE_VALID
)

// Mode says how much a Redactor masks.
type Mode int32

const (
	// ModeFast runs the rules alone (the default). Formerly ModePrecise.
	ModeFast Mode = C.OPENANONYMIZER_MODE_FAST
	// ModeFull also runs the judge model on the shapes the rules left uncovered (digit runs, letter-and-digit
	// codes, street names), masks those it scores at 0.70 or more, and runs its name tagger (Options.NamesModel).
	// Formerly ModeStrict.
	ModeFull Mode = C.OPENANONYMIZER_MODE_FULL
)

// NamesModel says whether ModeFull runs the judge model's name tagger, which finds people's names
// in running text (the JSON gives a person's given and family names as "parts").
type NamesModel int32

const (
	// NamesModelAuto runs it when the judge model has one (the default, the zero value); a model without one runs
	// the judge alone.
	NamesModelAuto NamesModel = C.OPENANONYMIZER_NAMES_MODEL_AUTO
	// NamesModelOff never runs the tagger: people's names and organisations come from the rules alone.
	NamesModelOff NamesModel = C.OPENANONYMIZER_NAMES_MODEL_OFF
	// NamesModelAlways runs it always: with a judge model that has none, every call fails with ErrJudge.
	NamesModelAlways NamesModel = C.OPENANONYMIZER_NAMES_MODEL_ALWAYS
)

// LimitPolicy says what a call does when a rule reaches its step limit and the scan of a text stops early, so
// the text may hold values that were not found.
type LimitPolicy int32

const (
	// LimitMask replaces the whole text with one <UNSCANNED_n> placeholder (the default).
	LimitMask LimitPolicy = C.OPENANONYMIZER_LIMIT_MASK
	// LimitRefuse fails the call with ErrIncomplete.
	LimitRefuse LimitPolicy = C.OPENANONYMIZER_LIMIT_REFUSE
	// LimitReport returns what was found; the JSON says "complete": false.
	LimitReport LimitPolicy = C.OPENANONYMIZER_LIMIT_REPORT
)

// DefaultMaxInputBytes is the default of Options.MaxInputBytes: 10 MiB.
const DefaultMaxInputBytes = 10 << 20

// Options configure a Redactor made by NewWithOptions. The zero value of a field means its default.
type Options struct {
	// MaxInputBytes is the largest input a call accepts, in UTF-8 bytes (0: DefaultMaxInputBytes). A larger one
	// fails with ErrInputTooLarge before any work is done.
	MaxInputBytes uint64
	// LimitPolicy is what a call does when a scan stops early (default LimitMask).
	LimitPolicy LimitPolicy
	// PlaceholderKey, when not empty, names each placeholder <TYPE_hex> instead of <TYPE_n>: the first
	// PlaceholderLength hex digits of HMAC-SHA256(key, type + "\x1f" + value), the same in every call and process
	// that uses the key. The key is not kept: it may be wiped once NewWithOptions returns.
	PlaceholderKey []byte
	// PlaceholderLength is the number of hex digits of a keyed placeholder, 8 to 16 (0: the default, 12).
	PlaceholderLength int
	// Mode is ModeFast (default) or ModeFull.
	Mode Mode
	// JudgeModel is the judge model directory of ModeFull (tokenizer.json and
	// model_int8.onnx); empty: the OPENANONYMIZER_JUDGE_DIR environment variable, else the published model in the
	// local cache, which Open downloads when it is not there (see DownloadModel). It loads on first use, with
	// Microsoft's ONNX Runtime library from the ORT_DYLIB_PATH environment variable, else the model directory,
	// else the system's library search path.
	JudgeModel string
	// JudgeThreads is the number of threads the judge model runs on (0: the cores, at most 8).
	JudgeThreads int
	// NoNames turns off the detection of people's names (PERSON), which is on by default.
	NoNames bool
	// NamesModel is NamesModelAuto (default), NamesModelOff or NamesModelAlways.
	NamesModel NamesModel
	// Quasi turns on the quasi-identifiers (QUASI_*: age, gender, nationality, occupation, place) of labelled
	// fields in a text that names a person.
	Quasi bool
	// Special turns on the special categories (SPECIAL_*: health, religion, ethnicity, criminal record, politics,
	// biometrics) of labelled fields in a text that names a person.
	Special bool
	// Replace is what a match is replaced by; zero is ReplacePlaceholder, or ReplaceKeyed with a PlaceholderKey.
	// With ReplaceSurrogate and a PlaceholderKey the same value gets the same surrogate in every call; without a
	// key, the key is random per call.
	Replace Replace
	// SurrogateProfile is SurrogateInvalid (default) or SurrogateValid.
	SurrogateProfile SurrogateProfile
}

// Redactor is a handle to an immutable engine instance; share one across goroutines.
type Redactor struct {
	p *C.OpenAnonymizerRedactor
	// maxInputBytes is the engine's size limit, checked before the input is copied to C memory.
	maxInputBytes uint64
}

// New returns a redactor (mode "fast") with the default options. Its memory is released by Close or, failing
// that, a finalizer.
func New() *Redactor {
	return NewWithOptions(Options{})
}

// NewWithOptions returns a redactor with the given options, as New. An unknown LimitPolicy, a PlaceholderLength
// outside 8 to 16, or a Mode whose judge model cannot be set up gives a redactor whose calls return
// ErrNilRedactor; Open reports why instead.
func NewWithOptions(o Options) *Redactor {
	r, err := Open(o)
	if err != nil {
		return &Redactor{}
	}
	return r
}

// Open returns a redactor with the given options, or the reason it cannot: ErrJudgeModel, ErrModelDownload,
// ErrInvalidMode, ErrInvalidOption, or ErrNilRedactor for an unknown LimitPolicy or NamesModel, or a
// PlaceholderLength outside 8 to 16. Its memory is released by Close or, failing that, a finalizer.
func Open(o Options) (*Redactor, error) {
	opts := C.openanonymizer_options_default()
	if o.MaxInputBytes != 0 {
		opts.max_input_bytes = C.size_t(min(o.MaxInputBytes, uint64(^C.size_t(0))))
	}
	opts.limit_policy = C.int32_t(o.LimitPolicy)
	p := C.openanonymizer_redactor_new_with(&opts)
	if p != nil && len(o.PlaceholderKey) > 0 {
		p = withPlaceholderKey(p, o.PlaceholderKey, o.PlaceholderLength)
	}
	if p == nil {
		return nil, ErrNilRedactor
	}
	if o.Mode != ModeFast {
		var err error
		if p, err = withMode(p, o); err != nil {
			return nil, err
		}
	}
	if o.NoNames || o.Quasi || o.Special {
		if p = withCategories(p, !o.NoNames, o.Quasi, o.Special); p == nil {
			return nil, ErrNilRedactor
		}
	}
	if o.NamesModel != NamesModelAuto {
		if p = withNamesModel(p, o.NamesModel); p == nil {
			return nil, ErrNilRedactor
		}
	}
	if o.Replace != ReplacePlaceholder || o.SurrogateProfile != SurrogateInvalid {
		if o.Replace == ReplacePlaceholder && len(o.PlaceholderKey) > 0 {
			o.Replace = ReplaceKeyed
		}
		var err error
		if p, err = withReplace(p, o); err != nil {
			return nil, err
		}
	}
	r := &Redactor{p: p, maxInputBytes: uint64(opts.max_input_bytes)}
	runtime.SetFinalizer(r, func(r *Redactor) { C.openanonymizer_redactor_free(r.p) })
	return r, nil
}

// withMode replaces the engine handle p by one in the mode of o, with its judge model.
func withMode(p *C.OpenAnonymizerRedactor, o Options) (*C.OpenAnonymizerRedactor, error) {
	defer C.openanonymizer_redactor_free(p)
	if o.JudgeThreads < 0 {
		return nil, fmt.Errorf("openanonymizer: JudgeThreads must not be negative, got %d", o.JudgeThreads)
	}
	var dir *C.char
	if o.JudgeModel != "" {
		dir = C.CString(o.JudgeModel)
		defer C.free(unsafe.Pointer(dir))
	}
	var status C.int32_t
	out := C.openanonymizer_redactor_with_mode(p, C.int32_t(o.Mode), dir, C.size_t(o.JudgeThreads), &status)
	if out == nil {
		return nil, statusError(status)
	}
	return out, nil
}

// withPlaceholderKey replaces the engine handle p by one with keyed placeholders (nil when the length is out of
// range, a negative one included).
func withPlaceholderKey(p *C.OpenAnonymizerRedactor, key []byte, length int) *C.OpenAnonymizerRedactor {
	defer C.openanonymizer_redactor_free(p)
	k := (*C.uint8_t)(unsafe.Pointer(&key[0]))
	return C.openanonymizer_redactor_with_placeholder_key(p, k, C.size_t(len(key)), C.size_t(length))
}

// withReplace replaces the engine handle p by one with the replacement options of o.
func withReplace(p *C.OpenAnonymizerRedactor, o Options) (*C.OpenAnonymizerRedactor, error) {
	defer C.openanonymizer_redactor_free(p)
	var status C.int32_t
	out := C.openanonymizer_redactor_with_replace(p, C.int32_t(o.Replace), C.int32_t(o.SurrogateProfile), &status)
	if out == nil {
		return nil, statusError(status)
	}
	return out, nil
}

// withCategories replaces the engine handle p by one with the given person finders.
func withCategories(p *C.OpenAnonymizerRedactor, names, quasi, special bool) *C.OpenAnonymizerRedactor {
	defer C.openanonymizer_redactor_free(p)
	return C.openanonymizer_redactor_with_categories(p, C.bool(names), C.bool(quasi), C.bool(special))
}

// withNamesModel replaces the engine handle p by one with the name tagger setting m (nil for an unknown one).
func withNamesModel(p *C.OpenAnonymizerRedactor, m NamesModel) *C.OpenAnonymizerRedactor {
	defer C.openanonymizer_redactor_free(p)
	return C.openanonymizer_redactor_with_names_model(p, C.int32_t(m))
}

// Close frees the engine handle now. Calls after Close return ErrNilRedactor; Close must not run concurrently
// with other calls on the same Redactor.
func (r *Redactor) Close() {
	if r == nil || r.p == nil {
		return
	}
	C.openanonymizer_redactor_free(r.p)
	r.p = nil
	runtime.SetFinalizer(r, nil)
}

// RedactJSON returns the engine's JSON result: {"text": redacted, "matches": [...]} with code-point and UTF-8
// byte offsets and "complete" (false when a scan stopped early at a rule's step limit; byte-identical across all
// bindings), or ErrInputTooLarge, or ErrIncomplete under LimitRefuse.
func (r *Redactor) RedactJSON(text string) (string, error) {
	return r.call(text, func(p *C.OpenAnonymizerRedactor, s *C.char, n C.size_t, status *C.int32_t) *C.char {
		return C.openanonymizer_redact_json(p, s, n, status)
	})
}

// RedactMessagesJSON redacts a chat request, a JSON array of messages ({"role": ..., "content": ...} with string
// content or an array of content parts), with one placeholder mapping for all of them, and finds values split
// across two consecutive user messages. It returns {"messages", "findings", "placeholders", "texts", "complete"}
// as JSON (byte-identical across all bindings; "complete" as for RedactJSON), or ErrInvalidRequest, or
// ErrInputTooLarge (the limit applies to the whole request), or ErrIncomplete under LimitRefuse.
func (r *Redactor) RedactMessagesJSON(request string) (string, error) {
	return r.call(request, func(p *C.OpenAnonymizerRedactor, s *C.char, n C.size_t, status *C.int32_t) *C.char {
		return C.openanonymizer_redact_messages_json(p, s, n, status)
	})
}

// RedactReleaseJSON returns the values-free JSON result of text (offsets into the redacted text) and, apart from it,
// the JSON mapping from each replacement to its original value (both byte-identical across all bindings). Store the
// mapping separately, under the custody of the key: whoever holds it can restore the originals.
func (r *Redactor) RedactReleaseJSON(text string) (release, mapping string, err error) {
	var m *C.char
	release, err = r.call(text, func(p *C.OpenAnonymizerRedactor, s *C.char, n C.size_t, status *C.int32_t) *C.char {
		return C.openanonymizer_redact_release_json(p, s, n, &m, status)
	})
	if m != nil {
		mapping = C.GoString(m)
		C.openanonymizer_string_free(m)
	}
	return release, mapping, err
}

// Manifest returns the values-free run manifest of results, JSON results of this redactor (RedactJSON, the
// release of RedactReleaseJSON, RedactMessagesJSON): options, key fingerprint, per-type counts and what the
// replacements keep. It fails with ErrInvalidRequest for a string that is not such a result. MaxInputBytes does not
// apply: the results of many texts may be larger than any one of them.
func (r *Redactor) Manifest(results []string) (string, error) {
	list := "[" + strings.Join(results, ",") + "]"
	return r.callWithin(list, math.MaxUint64, func(p *C.OpenAnonymizerRedactor, s *C.char, n C.size_t, status *C.int32_t) *C.char {
		return C.openanonymizer_manifest_json(p, s, n, status)
	})
}

type cCall func(p *C.OpenAnonymizerRedactor, s *C.char, n C.size_t, status *C.int32_t) *C.char

// call passes the input to one C function of the engine and turns its result and status into Go values.
func (r *Redactor) call(input string, f cCall) (string, error) {
	if r == nil {
		return "", ErrNilRedactor
	}
	return r.callWithin(input, r.maxInputBytes, f)
}

// callWithin is call with an input of at most limit bytes.
func (r *Redactor) callWithin(input string, limit uint64, f cCall) (string, error) {
	if r == nil || r.p == nil {
		return "", ErrNilRedactor
	}
	// an oversized input is refused before it is copied
	if uint64(len(input)) > limit {
		return "", ErrInputTooLarge
	}
	cs := C.CString(input)
	defer C.free(unsafe.Pointer(cs))
	var status C.int32_t
	out := f(r.p, cs, C.size_t(len(input)), &status)
	runtime.KeepAlive(r)
	if out == nil {
		return "", statusError(status)
	}
	defer C.openanonymizer_string_free(out)
	return C.GoString(out), nil
}

// statusError is the error of a C status code other than OPENANONYMIZER_OK.
func statusError(status C.int32_t) error {
	switch status {
	case C.OPENANONYMIZER_ERR_INVALID_UTF8:
		return ErrInvalidUTF8
	case C.OPENANONYMIZER_ERR_NULL_ARG:
		return ErrNilRedactor
	case C.OPENANONYMIZER_ERR_INVALID_REQUEST:
		return ErrInvalidRequest
	case C.OPENANONYMIZER_ERR_INPUT_TOO_LARGE:
		return ErrInputTooLarge
	case C.OPENANONYMIZER_ERR_INCOMPLETE:
		return ErrIncomplete
	case C.OPENANONYMIZER_ERR_JUDGE_MODEL:
		return ErrJudgeModel
	case C.OPENANONYMIZER_ERR_JUDGE:
		return ErrJudge
	case C.OPENANONYMIZER_ERR_INVALID_MODE:
		return ErrInvalidMode
	case C.OPENANONYMIZER_ERR_MODEL_DOWNLOAD:
		return ErrModelDownload
	case C.OPENANONYMIZER_ERR_INVALID_OPTION:
		return ErrInvalidOption
	case C.OPENANONYMIZER_ERR_NO_RANDOM:
		return ErrNoRandom
	default:
		return ErrInternal
	}
}

// DownloadModel downloads the published judge model of ModeFull into the cache, unless the
// cache already holds it (checked by SHA-256), and returns its directory: <root>/judge/<revision>/, where <root> is
// cacheDir, or when empty the OPENANONYMIZER_CACHE_DIR environment variable, else openanonymizer in the platform's
// cache directory. It fails with ErrModelDownload when a download fails or a file does not match, and with
// ErrJudgeModel offline (OPENANONYMIZER_OFFLINE=1) without the model in the cache.
func DownloadModel(cacheDir string) (string, error) {
	var dir *C.char
	if cacheDir != "" {
		dir = C.CString(cacheDir)
		defer C.free(unsafe.Pointer(dir))
	}
	var status C.int32_t
	out := C.openanonymizer_download_model(dir, &status)
	if out == nil {
		return "", statusError(status)
	}
	defer C.openanonymizer_string_free(out)
	return C.GoString(out), nil
}

// Version returns the engine version.
func Version() string { return C.GoString(C.openanonymizer_version()) }
