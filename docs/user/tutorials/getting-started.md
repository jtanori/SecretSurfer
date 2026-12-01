# Getting Started with SecretWeaver

This tutorial uses **synthetic values and local files only**. It does not
connect to or change a remote provider. Install the binary from a checkout as
shown in the [development guide](../../engineering/development.md#installing-the-binary-locally).
For full command details and limitations, see the [CLI reference](../reference/cli-reference.md).

## 1. Start in a disposable project

```bash
mkdir secretweaver-demo && cd secretweaver-demo
secretweaver init
```

In an interactive terminal, `init` guides you through local stages, secret
names, required/optional choices and basic format hints. You can choose local
dotenv files to inspect by name; the tool asks before reading each selected
file and shows a values-free schema preview before creating it. Cancellation
or EOF does not create the schema. It does not connect to a remote, edit an
existing schema or automatically create dotenv files.

For the **rest of this tutorial**, use the predictable starter scaffold in a
new empty directory instead. `--ci` deliberately disables the interactive
wizard; it is also the non-TTY behavior:

```bash
mkdir ../secretweaver-scaffold-demo && cd ../secretweaver-scaffold-demo
secretweaver --ci init
secretweaver check
```

The starter has `local`, `staging` and `production` stages and three secret
names. `init` refuses to overwrite an existing schema. To use your own
project, review and adjust the scaffold first; a guided editor for existing
schemas is not implemented yet.

The schema is intended for **non-secret metadata**, but it can contain
user-supplied `default`, `example`, description and provider fields. Never put
real credentials or values in it; review it before sharing or committing.
Secret names and project information may also be sensitive. See
[why the schema can be shared](../explanation/why-schema-is-safe.md).

## 2. Create local synthetic data

Before using real values in any project, verify that the destination is ignored
and not already tracked by Git; ignoring a file does not untrack it. These
commands use obviously fake sample data:

```bash
cat > .env.local <<'EOF'
DATABASE_URL=postgresql://localhost:5432/demo
API_SECRET_KEY=synthetic-test-value-0123456789abcdef
LOG_LEVEL=debug
EOF
secretweaver validate --stage local
```

The starter schema includes validation requirements for these names. Command
output and exit codes should indicate whether the selected stage passes; do not
share unreviewed output or files containing real values.

## 3. Inspect local setup and preview an example

```bash
secretweaver doctor --stage local --example-output .env.example
secretweaver example --stage local
```

`doctor` does not read or create the selected example output. The `example`
command previews names with empty values; it does not copy actual values or
schema defaults. Only add `--write` after reviewing the destination and
preview. Existing-file options and non-Unix limitations are explained in the
[CLI reference](../reference/cli-reference.md#example).

To preview an import from a **dotenv-formatted** export into a local file:

```bash
secretweaver import-env --from exported.env --output .env.local
```

This previews without writing or contacting providers. Applying requires an
explicit `--write`; inspect conflict behavior, Git tracking and platform limits
first. Arbitrary CLI status output is not necessarily dotenv data. See
[`import-env`](../reference/cli-reference.md#import-env).

## 4. Preview before synchronizing

```bash
secretweaver push --stage staging --from .env.local --dry-run
```

The starter's staging provider is a local `.env.staging` file. The dry run
previews rather than writing. **Legacy schemas push to all effective providers
for the stage**, including inherited providers. If you configure remotes, a
non-dry-run push can change them and may partially succeed. Always review exact
provider scopes, targets and consequences before explicitly authorizing a
write. The new per-secret routing and Vercel safety preview APIs are not yet
integrated into ordinary CLI writes.

`secretweaver migrate-routing` is an offline preview only: it does not save
IDs or choices or enable routed writes. `secretweaver discover --stage STAGE`
previews configured remote scopes offline; an interactive `--choose` requires
selection and explicit consent for a names-only read. GitHub withholds secret
values and some Vercel values may be unavailable; unavailable is not the same
as absent. See [`migrate-routing`](../reference/cli-reference.md#migrate-routing)
and [`discover`](../reference/cli-reference.md#discover).

## Next steps

- [CLI reference](../reference/cli-reference.md),
  [schema reference](../reference/schema-reference.md) and
  [provider capabilities](../reference/providers.md).
- [CI/CD setup](../how-to/ci-cd.md), [real-world examples](../how-to/examples.md)
  and [troubleshooting](../how-to/troubleshooting.md).
- Development status and pending workflows: [execution matrix](../../../plans/workflow-execution-matrix-0.2.md).
