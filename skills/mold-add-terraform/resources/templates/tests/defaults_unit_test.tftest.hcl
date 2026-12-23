mock_provider "google" {}

variables {
  project_id       = "mold-unit-test-project"
  region           = "us-central1"
  environment      = "dev"
  application_name = "mold-demo"
}

run "dev_defaults_disable_deletion_protection_and_cloud_sql" {
  command = plan

  variables {
    enable_database_secret = false
  }

  assert {
    condition     = google_cloud_run_v2_service.app.deletion_protection == false
    error_message = "Dev Cloud Run services should default deletion_protection to false for clean teardown"
  }

  assert {
    condition     = length(google_sql_database_instance.main) == 0
    error_message = "Cloud SQL should not be provisioned unless enable_cloud_sql is true"
  }

  assert {
    condition     = length(google_secret_manager_secret.database_url) == 0
    error_message = "Database URL secret should not be provisioned for stateless services"
  }

  assert {
    condition     = length(google_cloud_run_v2_service_iam_member.public_invoker) == 0
    error_message = "Cloud Run should remain private by default when allow_unauthenticated is false"
  }
}

run "prod_enables_deletion_protection_by_default" {
  command = plan

  variables {
    environment      = "prod"
    enable_cloud_sql = true
  }

  assert {
    condition     = google_cloud_run_v2_service.app.deletion_protection == true
    error_message = "Prod Cloud Run services must enable deletion_protection by default"
  }

  assert {
    condition     = length(google_sql_database_instance.main) == 1
    error_message = "Cloud SQL must be created when enable_cloud_sql is true"
  }

  assert {
    condition     = google_sql_database_instance.main[0].deletion_protection == true
    error_message = "Prod Cloud SQL must enable deletion_protection by default"
  }
}

run "teardown_override_unlocks_prod_deletion_protection" {
  command = plan

  variables {
    environment         = "prod"
    enable_cloud_sql    = true
    deletion_protection = false
  }

  assert {
    condition     = google_cloud_run_v2_service.app.deletion_protection == false
    error_message = "Explicit deletion_protection = false must unlock Cloud Run for two-phase teardown"
  }

  assert {
    condition     = google_sql_database_instance.main[0].deletion_protection == false
    error_message = "Explicit deletion_protection = false must unlock Cloud SQL for two-phase teardown"
  }
}
