//! GCP Terraform (`infra/gcp/`) scaffolding.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use super::templates::{FileMode, TemplateWriter};

/// Scaffolds `infra/gcp/` (shared by `mold init` and `mold add terraform`).
///
/// # Errors
///
/// Returns an error if any Terraform template cannot be read or written.
pub fn scaffold_terraform(
    tf_templates: &Path,
    root: &Path,
    is_monorepo: bool,
    replacements: &BTreeMap<&str, String>,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let tf_root = root.join("infra/gcp");
    for (src, dest, mode) in [
        ("terraform.tf.tmpl", "terraform.tf", FileMode::Regular),
        ("providers.tf.tmpl", "providers.tf", FileMode::Regular),
        ("variables.tf.tmpl", "variables.tf", FileMode::Regular),
        ("locals.tf.tmpl", "locals.tf", FileMode::Regular),
        ("main.tf.tmpl", "main.tf", FileMode::Regular),
        ("outputs.tf.tmpl", "outputs.tf", FileMode::Regular),
        (
            "terraform.tfvars.example.tmpl",
            "terraform.tfvars.example",
            FileMode::Regular,
        ),
        ("scripts/setup.sh", "scripts/setup.sh", FileMode::Executable),
        (
            "scripts/teardown.sh",
            "scripts/teardown.sh",
            FileMode::Executable,
        ),
        (
            "tests/defaults_unit_test.tftest.hcl",
            "tests/defaults_unit_test.tftest.hcl",
            FileMode::Regular,
        ),
        (
            "tests/validation_unit_test.tftest.hcl",
            "tests/validation_unit_test.tftest.hcl",
            FileMode::Regular,
        ),
    ] {
        writer.copy_template(
            &tf_templates.join(src),
            &tf_root.join(dest),
            replacements,
            mode,
        )?;
    }

    if is_monorepo {
        writer.write_rendered(
            &tf_root.join("moon.yml"),
            "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"other\"\nlayer: \"configuration\"\nstack: \"infrastructure\"\ntags:\n  - \"infra\"\n  - \"terraform\"\ntoolchains:\n  default: \"system\"\n",
            FileMode::Regular,
        )?;
    }
    Ok(())
}
