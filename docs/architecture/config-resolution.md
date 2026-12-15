# Config resolution

*How dotsync turns a config path into a validated, direction-specific mapping list, and how it knows which files on disk it read.* Complementary to [ADR 0009](decisions/0009-a-configuration-is-self-contained-and-strict.md), which records why a configuration defines its own variables and refuses what it does not understand; this records how resolution behaves, so the mental model can be rebuilt without reading all the code.

## The mental model

Resolution is **lossy on purpose**. `source` is replaced by the tree it points at and each `include` is consumed by the deep-merge, so the tree that reaches the rest of the program has no memory of the files that produced it. That is the right shape for a merged configuration, and it is why the loader returns a provenance beside the tree: without it the only file the program could still name is the pointer, the one file nobody edits.

The second idea: **paths resolve against an environment the configuration takes part in.** A `$VAR` gets its value from the process environment, then from the configuration's `[vars]`, then from the XDG default for the five base directories. A variable none of them defines is unset, and a mapping that names one is invalid, never silently rooted at `/`.

The third: **a configuration can be both an input to a run and a payload of it.** The mappings that decide what gets copied are themselves copyable. dotsync reports that and never refuses it.

## How it works

```
  path --> parse (TOML table)
             |
             v
      has "source"? --yes--> the file it names is parsed instead
             |                        |
             no                       v
             |                 (an include resolves beside the
             v                  file that names it)
      each "include", in order <------+
             |
             v
      deep_merge(includes..., the file itself) --> Table + Provenance
             |
             v
      [vars] --> Env (process, then [vars], then XDG defaults)
             |
             v
      validate: known keys, mapping shape, hook keys
             |
             v
      Config::mappings() --> Vec<Mapping>, each resolved against Env
```

The resolver:

- Follows a `source` pointer, which must be the file's only key, and refuses a pointer at a pointer.
- Merges each `include` in the order written, then the including file on top. An include is resolved beside the file that names it, so a configuration in a repository includes its sibling base. An include never includes another.
- Merges tables key by key, **concatenates lists base first**, and replaces any other value. List concatenation is why a machine overlay adds mappings to a shared base.
- Records the host file, the source and the includes. Every error carries the files read on the way to it, the pointer first.

The configuration:

- Builds the direction's list: the direction's own one-way mappings first, then the two-way `[[sync.mappings]]` with `local` and `remote` exchanged by direction, then the `[[sync.<shorthand>]]` entries in a fixed order. A shorthand's `as` names its path differently in the mirror.
- Offers the two-way mappings in either orientation whichever direction it was loaded for, which is what the drift read and a reversed apply use.
- Refuses an unknown key at the top level, in `[sync]`, and in each kind of mapping, naming the key and the valid ones.

There is no on-disk cache: this TOML parses in well under a millisecond.

### The self-reference trap

One question is asked for each provenance file: *would applying this mapping move it?*

```
  for each file in the provenance      (host, source, includes)
      for each VALID mapping
          inside its destination and not filtered  -> overwritten
          inside its source and not filtered       -> copied out
```

The two roles are different consequences, not two phrasings of one:

- **Overwritten** (the configuration is on the destination side, typically a pull): the run rewrites the configuration it was planned from. An incoming rule is delivered by a run governed by the previous rules, so it governs nothing until the run after that.
- **Copied out** (on the source side, typically a push): the run copies the live configuration over the far copy. An edit made there is reverted without ever being listed as a difference.

The plain output prints this as the *Config synced by this run* block, and the cockpit draws the same finding as a caveat line. The detection lives in the config layer so the two cannot disagree.

**It reports; it does not refuse.** A folder mapping legitimately covers a tree that happens to contain the configuration.

## Failure modes

- **Config file missing** → the load fails with the `dotsync setup` hint. At a terminal a preview shows it as a setup screen; the same words go to standard error. Exit 1.
- **`source` combined with other keys, or pointing nowhere** → refused, the expanded path named.
- **Chained `source` or `include`** → refused with the offending file named.
- **Include missing** → `Included file not found: <resolved path>`, resolved beside the *source* when there is one, which is the usual surprise.
- **An unknown or misspelled key** → refused, naming the key, where it is and the keys valid there.
- **A variable nothing defines** → the configuration loads; each mapping naming it is invalid, with the variable named and the fix.
- **No mappings for the direction** → refused: the direction's section or `[sync]` must contribute at least one.
- **A mapping moves the live configuration** → reported, never refused. See above.

## See also

- [ADR 0009](decisions/0009-a-configuration-is-self-contained-and-strict.md), the decision behind the format's strictness and `[vars]`
- [Writing the configuration](../guides/configuration.md), the user-facing guide
- [The TUI cockpit](tui-cockpit.md) and [Drift](drift.md), the other consumers of the resolved configuration
