#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TF_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${TF_DIR}"

TFVARS_FILE="${1:-terraform.tfvars}"
if [[ ! -f "${TFVARS_FILE}" ]]; then
  echo "Missing ${TFVARS_FILE}. Pass the target .tfvars file to teardown." >&2
  exit 1
fi

echo "==> Preparing two-phase GCP teardown (${TFVARS_FILE})"
terraform init -input=false

echo ""
read -r -p "DESTROY all Terraform-managed resources for ${TFVARS_FILE}? Type 'destroy' to continue: " CONFIRM
if [[ "${CONFIRM}" != "destroy" ]]; then
  echo "Aborted. No resources destroyed."
  exit 1
fi

# Phase 1: Unlock deletion_protection on stateful resources & Cloud Run before destroy.
echo "==> Phase 1: Disabling deletion_protection prior to destroy"
terraform apply -auto-approve -var-file="${TFVARS_FILE}" -var="deletion_protection=false"

# Phase 2: Generate and apply destroy plan.
echo "==> Phase 2: Planning destruction"
terraform plan -destroy -var-file="${TFVARS_FILE}" -var="deletion_protection=false" -out=tfdestroy

echo ""
read -r -p "Confirm final destroy of the resources listed above? Type 'yes' to continue: " FINAL_CONFIRM
if [[ "${FINAL_CONFIRM}" != "yes" ]]; then
  rm -f tfdestroy
  echo "Aborted before destroy."
  exit 1
fi

terraform apply tfdestroy
rm -f tfdestroy

REMAINING="$(terraform state list || true)"
if [[ -n "${REMAINING}" ]]; then
  echo "WARNING: Remaining resources in Terraform state:" >&2
  echo "${REMAINING}" >&2
  exit 1
fi

echo "==> Teardown complete. Zero resources remain in Terraform state."
