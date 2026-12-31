---
name: mold-add-terraform
description: >-
  Adds GCP Terraform infrastructure (Cloud Run v2, Artifact Registry, least-privilege
  IAM, conditional Secret Manager & optional Cloud SQL Postgres) with deterministic
  setup and two-phase teardown scripts plus offline mock-provider .tftest.hcl unit
  tests. Works with standalone Next.js, standalone Rust, or Moon monorepos without
  duplicating global Terraform or gcloud skills. Use when adding GCP Cloud Run / Cloud SQL Terraform infrastructure to a Next.js, Rust, or Moon project (even if Mold is not mentioned).
---

# mold-add-terraform

Add repeatable, two-way **GCP Terraform** infrastructure (`infra/gcp/`) that aligns with your global `terraform-style-guide`, `terraform-test`, `refactor-module`, and `gcloud` skills (never duplicate those skills into `.agents/skills/`).

## What It Scaffolds (`infra/gcp/`)

- Standard HashiCorp layout: `terraform.tf` (`required_version`, `hashicorp/google`), `providers.tf`, `variables.tf` (typed + validated), `locals.tf`, `main.tf`, `outputs.tf`, `terraform.tfvars.example`.
- **Zero unnecessary GCP resources:** `google_secret_manager_secret.database_url` and `secretmanager.googleapis.com` are provisioned only when `var.enable_database_secret` or `var.enable_cloud_sql` is `true` (auto-synced to whether Postgres is active in your repo).
- **Safe GCP teardown by design:**
  - `google_project_service` sets `disable_on_destroy = false` and `disable_dependent_services = false` so destroying an environment never disables project-wide APIs.
  - `var.deletion_protection` defaults to `true` in `prod` and `false` in `dev`/`staging`, wired across Cloud Run v2 and optional Cloud SQL Postgres.
- **Setup & Two-Phase Teardown scripts:**
  - `infra/gcp/scripts/setup.sh`: Runs `terraform fmt -check`, `terraform init`, `terraform validate`, `terraform test`, `terraform plan -out=tfplan`, and requires explicit confirmation before `terraform apply`.
  - `infra/gcp/scripts/teardown.sh`: Requires explicit `destroy` confirmation, runs **Phase 1** (`terraform apply -var="deletion_protection=false"`), runs **Phase 2** (`terraform plan -destroy` → confirmation → `terraform apply tfdestroy`), and verifies `terraform state list` is empty.
- **Offline Unit Tests (`tests/*_unit_test.tftest.hcl`):** Uses `mock_provider "google" {}` and `command = plan` so `terraform test` verifies defaults, `prod` protection, teardown unlock, and variable validations with **zero GCP credentials**.
- **Moon integration:** In Moon monorepos, writes `infra/gcp/moon.yml` (`tags: ['infra', 'terraform']`, `toolchains: { default: 'system' }`) and `.moon/tasks/tag-terraform.yml`.

## Steps

### 1. Add `infra/gcp/` via `bin/mold`

Pass `--terraform` during `mold init`, or add it to any existing repo with:

```bash
<mold-root>/bin/mold add terraform --target .
```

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

Then run `<mold-root>/bin/mold audit --project .` and confirm **zero** Critical/Recommended findings.
