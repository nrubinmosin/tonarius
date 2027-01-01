# Changelog fragments

Write each change's release notes in its own `changes/<slug>.md` file. Name
it after the branch without its prefix. For example, `slice/pane-focus` uses
`changes/pane-focus.md`. Choose a unique slug of lowercase letters, digits,
and hyphens. Keep `## [Unreleased]` in `CHANGELOG.md` empty.

Use one or more of `### Added`, `### Changed`, `### Deprecated`, `### Removed`,
`### Fixed`, and `### Security`. Give each heading at least one `- ` bullet.

The notes are short, clear and to the point:

- A bullet is **one line of at most 160 characters**, never wrapped.
- It tells one thing a person who uses Tonarius would notice, said as what is true
  now: no "Before, ...", no reasons, no inner names.
- A small fix that nobody would look for is left out, or told together with its
  neighbors.
- A fragment has **at most four bullets**.
- Keep what a person has to do or would be surprised by: a needed update, a
  limit, a changed default, a security fix. For security, say what is fixed,
  never how it could be used.

```markdown
### Fixed

- Tonarius remembers which pane was selected when the window closes.
```

When a change covered by the check needs no release note, use a single
`### None` heading followed by one line that says why.

```markdown
### None

This change only adds coverage to an existing test module.
```

`./scripts/check-changes.ps1` checks the fragments: the form, the line length and
the count. At release time,
`./scripts/release.ps1 -Bump <version>` groups the entries by heading and
removes the collected files, including exemptions.
