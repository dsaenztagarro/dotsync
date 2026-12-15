# 0010. Check each view's composition against its page state

**Status:** Accepted · **Scope:** `src/cockpit/view.rs`, `design/frames/`, `make design` · **Decision:** a test reduces each cockpit view and the page state that draws it to an outline of regions, nesting and row order, at the page's own size, and fails when the two differ; the page's grid is vendored as text beside the token set.

## Context

The cockpit's frame tests hold the shared system's component contracts: one header row, a bordered body, the panel's title and meta, one footer row.
Nothing held a view against the page that draws it, so a view could keep every contract and still put its panels, its labels or its keys in another order than the page.
The design repository now mirrors the project's pages, and its screenshot script can read a state as the rows and columns of text a terminal would hold.
A screenshot and a terminal frame are not comparable; two grids of text are.

## Decision

```
dotsync-ds/pages  ->  bin/shots  ->  <state>.txt  ->  make design  ->  design/frames/<view>.txt
                                                                              |
                         cockpit view at the grid's columns and rows  ->  outline  ==  outline
```

- **The outline** is the header, each panel with its title, what the panel holds in order (a column header, rows, the row position, a detail label), each panel's end, and the footer's keys. A count is a count whatever its value.
- **It leaves out** colour, padding, border weight, the sample's own paths and words, and how many rows a run of rows has. The token tests own colour; the frame tests own spacing.
- **The regions must be equal.** Detail labels and section headings must appear in the page's order, and a fixture need not fill every section the page's sample does.
- **One state a view**, the one that shows the view whole with its detail open: Changes, Drift, Mappings and Config.
- **`design/frames/` is data, vendored like the token set**, by the same command, from the same revision. It is never edited by hand.

## Alternatives considered

- **Compare pixels.** A terminal frame has none, and a rendering of one would test the renderer.
- **Compare the page's text as the browser lays it out.** A flex row reads as fragments, one a line, so row order is lost; placing each character in its cell keeps it.
- **Compare every state of every page.** Each needs a fixture shaped like the page's sample, and most states differ only in data the outline leaves out.
- **Defer.** The fork waited on the first export mirrored into the design repository, which has happened.

## Consequences

- A view that reorders its panels, its detail labels or its keys fails a test that names the page.
- `make design` needs node and a browser to refresh the grids; without them it keeps the grids it has and says so, and the token set is still vendored.
- A page that changes its composition fails the test on the next `make design`, which is the moment to follow it or to brief the design project.
- The watch screen, the labelled blocks and the overlays are outside it: their pages do not declare a grid the script can read.

## References

- #20, the ticket; #24, the frame tests against the component contracts.
- [0004](0004-resolve-the-layout-per-frame-from-content-and-viewport.md), the layout the outline observes; [0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), the design boundary this adds a second file kind to.
