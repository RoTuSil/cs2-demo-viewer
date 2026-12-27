// Reads one demo and writes the playback stream to stdout.
package main

import (
	"errors"
	"fmt"
	"io"
	"os"
	"runtime/debug"

	dem "github.com/markus-wa/demoinfocs-golang/v5/pkg/demoinfocs"

	"demoweb/parser/stream"
)

func main() {
	sight := len(os.Args) == 4 && os.Args[1] == "--scan" && os.Args[2] == "--sight"
	look := sight || len(os.Args) == 3 && os.Args[1] == "--scan"
	rank := len(os.Args) == 3 && os.Args[1] == "--ranks"
	if len(os.Args) != 2 && !look && !rank {
		fmt.Fprintln(os.Stderr, "usage: parser [--scan [--sight] | --ranks] <demo>")
		os.Exit(2)
	}
	f, err := os.Open(os.Args[len(os.Args)-1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	defer f.Close()
	if rank {
		if err := ranks(f, os.Stdout); err != nil {
			os.Exit(3)
		}
		return
	}
	if look {
		if err := scan(f, os.Stdout, sight); err != nil {
			os.Exit(3)
		}
		return
	}
	debug.SetGCPercent(400) // there is memory to spare, and tidying up less often is faster
	w := stream.NewWriter(os.Stdout)
	summary := run(f, w)
	if summary["error"] != nil && w.Frames == 0 {
		// Nothing was written yet, so the server can still try another parser.
		fmt.Fprintln(os.Stderr, summary["error"])
		os.Exit(4)
	}
	if err := w.End(summary); err != nil {
		os.Exit(3)
	}
}

// run parses as far as it can. A damaged or truncated demo still plays up to the point that could be read.
func run(f io.Reader, w *stream.Writer) (summary map[string]any) {
	summary = map[string]any{}
	p := dem.NewParserWithConfig(f, config())
	defer p.Close()
	r := newRecorder(p, w)
	watchHeader(p, r)
	defer func() {
		if e := recover(); e != nil {
			summary["error"] = fmt.Sprint(e)
		}
		summary["map"] = r.mapName
		summary["rate"] = p.TickRate()
		summary["rounds"] = r.rounds
	}()
	err := p.ParseToEnd()
	if errors.Is(err, dem.ErrUnexpectedEndOfDemo) {
		summary["truncated"] = true
	} else if err != nil {
		summary["error"] = err.Error()
	}
	return summary
}
