name: Feature Request
description: Propose an enhancement to SecretWeaver
labels: ["enhancement"]
body:
  - type: textarea
    id: problem
    attributes:
      label: Problem / motivation
      description: What are you trying to do that is hard or impossible today?
    validations:
      required: true
  - type: textarea
    id: proposal
    attributes:
      label: Proposed solution
      description: What should SecretWeaver do? CLI shape, schema additions, defaults?
    validations:
      required: true
  - type: textarea
    id: alternatives
    attributes:
      label: Alternatives considered
  - type: dropdown
    id: area
    attributes:
      label: Area
      options:
        - CLI
        - schema format
        - provider
        - validation engine
        - security
        - distribution / installation
        - documentation
        - other
    validations:
      required: true
  - type: checkboxes
    id: checks
    attributes:
      label: Checklist
      options:
        - label: This keeps `secretweaver.yaml` safe to commit (no secret values)
          required: true
        - label: I searched existing issues for duplicates
          required: true
