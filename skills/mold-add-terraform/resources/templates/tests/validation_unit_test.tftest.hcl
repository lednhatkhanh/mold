mock_provider "google" {}

variables {
  project_id       = "mold-unit-test-project"
  region           = "us-central1"
  application_name = "mold-demo"
}

run "rejects_invalid_environment" {
  command = plan

  variables {
    environment = "qa"
  }

  expect_failures = [
    var.environment,
  ]
}

run "rejects_uppercase_application_name" {
  command = plan

  variables {
    application_name = "MoldApp"
  }

  expect_failures = [
    var.application_name,
  ]
}

run "rejects_zero_max_instances" {
  command = plan

  variables {
    max_instance_count = 0
  }

  expect_failures = [
    var.max_instance_count,
  ]
}
