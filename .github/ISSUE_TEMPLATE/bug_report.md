name: Bug Report
description: Something isn't working as documented
labels: ["bug"]
body:
  - type: markdown
    attributes:
      value: |
        Thanks for the report. For security issues, please **do not** file here — see
        [SECURITY.md](../../SECURITY.md) instead.
  - type: input
    id: version
    attributes:
      label: Version
      description: Output of `secretweaver --version` (or the git commit)
      placeholder: "secretweaver 0.1.0"
    validations:
      required: true
  - type: dropdown
    id: platform
    attributes:
      label: Platform
      options:
        - macOS (arm64)
        - macOS (x86_64)
        - Linux (x86_64)
        - Linux (arm64)
        - Windows (WSL2)
        - Windows (native)
        - Other
    validations:
      required: true
  - type: textarea
    id: what-happened
    attributes:
      label: What happened?
      description: What did you run, and what happened?
      render: shell
      placeholder: |
        secretweaver validate --stage local
        # → ...
    validations:
      required: true
  - type: textarea
    id: expected
    attributes:
      label: What did you expect?
    validations:
      required: true
  - type: textarea
    id: schema
    attributes:
      label: Relevant schema / .env fragments (secret values redacted!)
      description: Strip all real values. Use placeholders like `sk_live_REDACTED`.
      render: yaml
  - type: checkboxes
    id: checks
    attributes:
      label: Checklist
      options:
        - label: I redacted all secret values
          required: true
        - label: I searched existing issues for duplicates
          required: true
