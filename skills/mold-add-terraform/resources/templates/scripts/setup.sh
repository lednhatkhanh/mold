#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TF_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${TF_DIR}"

TFVARS_FILE="${1:-terraform.tfvars}"
if [[ ! -f "${TFVARS_FILE}" ]]; then
  echo "Missing ${TFVARS_FILE}. Copy terraform.tfvars.example to ${TFVARS_FILE} and set project_id first." >&2
  exit 1
fi

echo "==> Preflight checks (fmt, init, validate, mock unit tests)"
terraform fmt -check -recursive
terraform init -input=false
terraform validate
terraform test

echo "==> Planning GCP infrastructure (${TFVARS_FILE})"
terraform plan -var-file="${TFVARS_FILE}" -out=tfplan

echo ""
read -r -p "Apply tfplan to GCP? Type 'yes' to continue: " CONFIRM
if [[ "${CONFIRM}" != "yes" ]]; then
  rm -f tfplan
  echo "Aborted. No changes applied."
  exit 1
fi

terraform apply tfplan
rm -f tfplan
echo "==> Setup complete."
