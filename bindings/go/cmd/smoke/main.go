// Command smoke redacts every text of a JSON list and prints one JSON line per text (compared with
// bindings/smoke/expected.jsonl by bindings/smoke/run_all.sh).
//
// Usage: go run ./cmd/smoke TEXTS.json [KEY_FILE [surrogate | release MESSAGES.json]]
//
// With KEY_FILE, placeholders are keyed by its bytes (compared with bindings/smoke/expected_keyed.jsonl); with
// "surrogate" too, values are replaced by surrogates under that key (bindings/smoke/expected_surrogate.jsonl); with
// "release", each text's release and mapping, the manifest of the releases and the chat result of MESSAGES.json
// (bindings/smoke/expected_release_surrogate.jsonl).
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"sync"

	openanonymizer "github.com/samtin0x/openanonymizer/bindings/go"
)

func main() {
	if len(os.Args) < 2 || len(os.Args) > 5 {
		fmt.Fprintln(os.Stderr, "usage: smoke TEXTS.json [KEY_FILE [surrogate | release MESSAGES.json]]")
		os.Exit(2)
	}
	raw, err := os.ReadFile(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var texts []string
	if err := json.Unmarshal(raw, &texts); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var opts openanonymizer.Options
	if len(os.Args) >= 3 {
		if opts.PlaceholderKey, err = os.ReadFile(os.Args[2]); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
	}
	if len(os.Args) >= 4 && (os.Args[3] == "surrogate" || os.Args[3] == "release") {
		opts.Replace = openanonymizer.ReplaceSurrogate
	}
	r := openanonymizer.NewWithOptions(opts)
	if len(os.Args) == 5 && os.Args[3] == "release" {
		if err := releases(r, texts, os.Args[4]); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		return
	}
	out := make([]string, len(texts))
	errs := make([]error, len(texts))
	var wg sync.WaitGroup // one shared Redactor, used from many goroutines
	for i, t := range texts {
		wg.Add(1)
		go func(i int, t string) {
			defer wg.Done()
			out[i], errs[i] = r.RedactJSON(t)
		}(i, t)
	}
	wg.Wait()
	for i, s := range out {
		if errs[i] != nil {
			fmt.Fprintln(os.Stderr, errs[i])
			os.Exit(1)
		}
		fmt.Println(s)
	}
}

// releases prints each text's release and mapping, the manifest of the releases and the chat result of the request
// in the file at messages.
func releases(r *openanonymizer.Redactor, texts []string, messages string) error {
	request, err := os.ReadFile(messages)
	if err != nil {
		return err
	}
	all := make([]string, 0, len(texts))
	for _, t := range texts {
		release, mapping, err := r.RedactReleaseJSON(t)
		if err != nil {
			return err
		}
		all = append(all, release)
		fmt.Println(release)
		fmt.Println(mapping)
	}
	manifest, err := r.Manifest(all)
	if err != nil {
		return err
	}
	chat, err := r.RedactMessagesJSON(string(request))
	if err != nil {
		return err
	}
	fmt.Println(manifest)
	fmt.Println(chat)
	return nil
}
