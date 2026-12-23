---
name: mold-add-terraform
description: >-
  Adds GCP Terraform infrastructure (Cloud Run v2, Artifact Registry, Secret Manager,
  least-privilege IAM, optional Cloud SQL Postgres) with deterministic setup and
  two-phase teardown scripts plus offline mock-provider .tftest.hcl unit tests.
  Works with standalone Next.js, standalone Rust, or Moon monorepos without duplicating
  global Terraform or gcloud skills. Use when deploying a Mold project to GCP.
---

# mold-add-terraform

Add repeatable, two-way **GCP Terraform** infrastructure (`infra/gcp/`) that aligns with your global `terraform-style-guide`, `terraform-test`, `refactor-module`, and `gcloud` skills (never duplicate those skills into `.agents/skills/`).

## What It Scaffolds (`infra/gcp/`)

- Standard HashiCorp layout: `terraform.tf` (`required_version`, `hashicorp/google`), `providers.tf`, `variables.tf` (typed + validated), `locals.tf`, `main.tf`, `outputs.tf`, `terraform.tfvars.example`.
- **Safe GCP teardown by design:**
  - `google_project_service` sets `disable_on_destroy = false` and `disable_dependent_services = false` so destroying an environment never disables project-wide APIs.
  - `var.deletion_protection` defaults to `true` in `prod` and `false` in `dev`/`staging`, wired across Cloud Run v2 and optional Cloud SQL Postgres.
- **Setup & Two-Phase Teardown scripts:**
  - `infra/gcp/scripts/setup.sh`: Runs `terraform fmt -check`, `terraform init`, `terraform validate`, `terraform test`, `terraform plan -out=tfplan`, and requires explicit confirmation before `terraform apply`.
  - `infra/gcp/scripts/teardown.sh`: Requires explicit `destroy` confirmation, runs **Phase 1** (`terraform apply -var="deletion_protection=false"`) to unlock protected resources, runs **Phase 2** (`terraform plan -destroy` → confirmation → `terraform apply tfdestroy`), and verifies `terraform state list` is empty.
- **Offline Unit Tests (`tests/*_unit_test.tftest.hcl`):** Uses `mock_provider "google" {}` and `command = plan` so `terraform test` verifies defaults, `prod` protection, teardown unlock, and variable validations with **zero GCP credentials**.
- **Moon integration:** In Moon monorepos, writes `infra/gcp/moon.yml` (`tags: ['infra', 'terraform']`, `toolchains: { default: 'system' }`) and `.moon/tasks/tag-terraform.yml` (`gcp:verify-fast`, `gcp:setup`, `gcp:teardown`).

## Steps

### 1. Scaffold `infra/gcp/`

Pass `--terraform` to `scaffold.ts` during `mold-init`, or add it to an existing repository:

```bash
node <mold-root>/scripts/scaffold.ts \
  --target . \
  --topology <single|monorepo> \
  --stacks <active-stacks> \
  --terraform
```

*(Without `--force`, existing application files are skipped untouched and only missing `infra/gcp/` files are written.)*

### 2. Guardrails

- **Never** commit `terraform.tfstate*`, `*.tfplan`, or real `terraform.tfvars` (only `terraform.tfvars.example`).
- **Never** execute `setup.sh`, `terraform apply`, or `teardown.sh` without explicit user confirmation.
- If running any `gcloud` helper command, follow the global `gcloud` skill rule: validate syntax with `gcloud help <leaf_command>` first.

### 3. Verify offline before handoff

```bash
cd infra/gcp
terraform fmt -check -recursive
terraform init -backend=false -input=false
terraform validate
terraform test
```

Then run `node <mold-root>/scripts/audit-project.ts --project .` and confirm **zero** Critical/Recommended findings.
