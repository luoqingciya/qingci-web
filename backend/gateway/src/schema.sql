
CREATE TABLE `alembic_version` (
  `version_num` varchar(32) NOT NULL,
  PRIMARY KEY (`version_num`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `backup_records` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `backup_id` varchar(64) NOT NULL,
  `mode` varchar(16) NOT NULL,
  `trigger` varchar(16) NOT NULL DEFAULT 'manual',
  `status` varchar(16) NOT NULL DEFAULT 'success',
  `filename` varchar(255) NOT NULL,
  `base_backup_id` varchar(64) DEFAULT NULL,
  `parent_backup_id` varchar(64) DEFAULT NULL,
  `size_bytes` bigint NOT NULL DEFAULT '0',
  `db_tables_total` int NOT NULL DEFAULT '0',
  `db_tables_changed` int NOT NULL DEFAULT '0',
  `files_total` int NOT NULL DEFAULT '0',
  `files_changed` int NOT NULL DEFAULT '0',
  `files_deleted` int NOT NULL DEFAULT '0',
  `app_version` varchar(32) NOT NULL,
  `alembic_revision` varchar(64) NOT NULL,
  `manifest_json` mediumtext,
  `error_message` text,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ix_backup_records_backup_id` (`backup_id`),
  KEY `ix_backup_records_base_backup_id` (`base_backup_id`),
  KEY `ix_backup_records_parent_backup_id` (`parent_backup_id`),
  KEY `ix_backup_records_created_at` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `categories` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(64) NOT NULL,
  `slug` varchar(64) NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_categories_slug` (`slug`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_answers` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `submission_id` bigint NOT NULL,
  `question_id` bigint NOT NULL,
  `user_answer` text,
  `score` decimal(5,2) NOT NULL,
  `auto_scored` tinyint(1) NOT NULL,
  `needs_manual_review` tinyint(1) NOT NULL,
  `reviewer_comment` text,
  `time_spent_sec` int DEFAULT NULL,
  `revision` bigint NOT NULL DEFAULT '0',
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exam_answers_submission_question` (`submission_id`,`question_id`),
  KEY `ix_exam_answers_needs_manual_review` (`needs_manual_review`),
  KEY `ix_exam_answers_question_id` (`question_id`),
  KEY `ix_exam_answers_submission_id` (`submission_id`),
  CONSTRAINT `fk_exam_answers_question_id_exam_questions` FOREIGN KEY (`question_id`) REFERENCES `exam_questions` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_exam_answers_submission_id_exam_submissions` FOREIGN KEY (`submission_id`) REFERENCES `exam_submissions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_client_info` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `submission_id` bigint NOT NULL,
  `ip` varchar(64) DEFAULT NULL,
  `ip_region` varchar(64) DEFAULT NULL,
  `user_agent` varchar(512) DEFAULT NULL,
  `os_name` varchar(64) DEFAULT NULL,
  `os_version` varchar(64) DEFAULT NULL,
  `browser_name` varchar(64) DEFAULT NULL,
  `browser_version` varchar(64) DEFAULT NULL,
  `device_type` varchar(32) DEFAULT NULL,
  `screen` varchar(32) DEFAULT NULL,
  `pixel_ratio` decimal(3,2) DEFAULT NULL,
  `language` varchar(32) DEFAULT NULL,
  `timezone` varchar(64) DEFAULT NULL,
  `fingerprint` varchar(128) DEFAULT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exam_client_info_submission` (`submission_id`),
  KEY `ix_exam_client_info_submission_id` (`submission_id`),
  CONSTRAINT `fk_exam_client_info_submission_id_exam_submissions` FOREIGN KEY (`submission_id`) REFERENCES `exam_submissions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_participants` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `exam_id` bigint NOT NULL,
  `name` varchar(64) NOT NULL,
  `student_no` varchar(64) NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exam_participants_exam_student` (`exam_id`,`student_no`),
  KEY `ix_exam_participants_exam_id` (`exam_id`),
  CONSTRAINT `fk_exam_participants_exam_id_exams` FOREIGN KEY (`exam_id`) REFERENCES `exams` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_questions` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `exam_id` bigint NOT NULL,
  `order_no` int NOT NULL,
  `type` tinyint NOT NULL,
  `stem` text NOT NULL,
  `options` json DEFAULT NULL,
  `answer` text,
  `analysis` text,
  `knowledge_tags` json DEFAULT NULL,
  `score` decimal(5,2) NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_exam_questions_exam_id` (`exam_id`),
  CONSTRAINT `fk_exam_questions_exam_id_exams` FOREIGN KEY (`exam_id`) REFERENCES `exams` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_stats` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `exam_id` bigint NOT NULL,
  `participant_count` int NOT NULL,
  `submitted_count` int NOT NULL,
  `avg_score` decimal(6,2) DEFAULT NULL,
  `median_score` decimal(6,2) DEFAULT NULL,
  `std_score` decimal(6,2) DEFAULT NULL,
  `max_score` decimal(6,2) DEFAULT NULL,
  `min_score` decimal(6,2) DEFAULT NULL,
  `pass_rate` decimal(5,2) DEFAULT NULL,
  `score_distribution` json DEFAULT NULL,
  `computed_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exam_stats_exam` (`exam_id`),
  CONSTRAINT `fk_exam_stats_exam_id_exams` FOREIGN KEY (`exam_id`) REFERENCES `exams` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exam_submissions` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `exam_id` bigint NOT NULL,
  `participant_id` bigint NOT NULL,
  `started_at` datetime NOT NULL,
  `submitted_at` datetime DEFAULT NULL,
  `total_score` decimal(6,2) NOT NULL,
  `status` tinyint NOT NULL,
  `session_nonce` varchar(64) DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exam_submissions_exam_participant` (`exam_id`,`participant_id`),
  KEY `ix_exam_submissions_exam_id` (`exam_id`),
  KEY `ix_exam_submissions_participant_id` (`participant_id`),
  KEY `ix_exam_submissions_status` (`status`),
  CONSTRAINT `fk_exam_submissions_exam_id_exams` FOREIGN KEY (`exam_id`) REFERENCES `exams` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_exam_submissions_participant_id_exam_participants` FOREIGN KEY (`participant_id`) REFERENCES `exam_participants` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `exams` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `title` varchar(255) NOT NULL,
  `token` varchar(32) NOT NULL,
  `mode` tinyint NOT NULL,
  `duration_min` int DEFAULT NULL,
  `start_at` datetime DEFAULT NULL,
  `end_at` datetime DEFAULT NULL,
  `status` tinyint NOT NULL,
  `archived` tinyint(1) NOT NULL,
  `archived_at` datetime DEFAULT NULL,
  `deleted_at` datetime DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `pass_score` decimal(6,2) DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_exams_token` (`token`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `login_ip_windows` (
  `ip_address` varchar(45) NOT NULL,
  `failures` int NOT NULL,
  `expires_at` datetime NOT NULL,
  `blocked_at` datetime DEFAULT NULL,
  `reason` varchar(160) DEFAULT NULL,
  PRIMARY KEY (`ip_address`),
  KEY `ix_login_ip_windows_expires_at` (`expires_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `login_rate_buckets` (
  `ip_address` varchar(45) NOT NULL,
  `next_ms` bigint NOT NULL,
  PRIMARY KEY (`ip_address`),
  KEY `ix_login_rate_buckets_next_ms` (`next_ms`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `notes` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `content` text NOT NULL,
  `tags` json DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ops_alert_configs` (
  `id` int NOT NULL AUTO_INCREMENT,
  `enabled` tinyint(1) NOT NULL DEFAULT '0',
  `smtp_enabled` tinyint(1) NOT NULL DEFAULT '0',
  `smtp_host` varchar(255) NOT NULL DEFAULT '',
  `smtp_port` int NOT NULL DEFAULT '465',
  `smtp_user` varchar(255) NOT NULL DEFAULT '',
  `smtp_password_encrypted` text,
  `smtp_from` varchar(255) NOT NULL DEFAULT '',
  `notify_email` varchar(255) NOT NULL DEFAULT '',
  `webhook_enabled` tinyint(1) NOT NULL DEFAULT '0',
  `webhook_provider` varchar(32) NOT NULL DEFAULT 'generic',
  `webhook_url_encrypted` text,
  `webhook_secret_encrypted` text,
  `alert_ssl_failure` tinyint(1) NOT NULL DEFAULT '1',
  `alert_ssl_expiring_days` int NOT NULL DEFAULT '14',
  `alert_backup_failure` tinyint(1) NOT NULL DEFAULT '1',
  `alert_resource_enabled` tinyint(1) NOT NULL DEFAULT '1',
  `disk_threshold_pct` int NOT NULL DEFAULT '85',
  `memory_threshold_pct` int NOT NULL DEFAULT '90',
  `todo_digest_enabled` tinyint(1) NOT NULL DEFAULT '0',
  `todo_digest_hour` int NOT NULL DEFAULT '8',
  `cooldown_minutes` int NOT NULL DEFAULT '60',
  `updated_at` datetime NOT NULL,
  `quiet_hours_enabled` tinyint(1) NOT NULL DEFAULT '0',
  `quiet_start_hour` int NOT NULL DEFAULT '0',
  `quiet_end_hour` int NOT NULL DEFAULT '7',
  `alert_login_new_device` tinyint(1) NOT NULL DEFAULT '1',
  `alert_recovery_enabled` tinyint(1) NOT NULL DEFAULT '1',
  `audit_retain_days` int NOT NULL DEFAULT '90',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ops_alert_history` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `alert_key` varchar(120) NOT NULL,
  `subject` varchar(255) NOT NULL,
  `level` varchar(16) NOT NULL DEFAULT 'warning',
  `status` varchar(16) NOT NULL,
  `channels` varchar(64) NOT NULL DEFAULT '',
  `detail` text NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_ops_alert_history_alert_key` (`alert_key`),
  KEY `ix_ops_alert_history_status` (`status`),
  KEY `ix_ops_alert_history_created_at` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ops_audit_logs` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `module` varchar(32) NOT NULL,
  `action` varchar(64) NOT NULL,
  `level` varchar(16) NOT NULL DEFAULT 'info',
  `actor` varchar(100) NOT NULL DEFAULT '',
  `ip_address` varchar(64) NOT NULL DEFAULT '',
  `target` varchar(255) NOT NULL DEFAULT '',
  `detail` text NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_ops_audit_logs_module` (`module`),
  KEY `ix_ops_audit_logs_action` (`action`),
  KEY `ix_ops_audit_logs_level` (`level`),
  KEY `ix_ops_audit_logs_created_at` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ops_kv_state` (
  `key` varchar(100) NOT NULL,
  `value_json` text NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`key`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ops_proxy_rules` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `domain` varchar(255) NOT NULL,
  `upstream_url` varchar(500) NOT NULL,
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `websocket` tinyint(1) NOT NULL DEFAULT '1',
  `client_max_body_mb` int NOT NULL DEFAULT '50',
  `remark` varchar(255) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  `require_auth` tinyint(1) NOT NULL DEFAULT '0',
  `health_check_path` varchar(120) NOT NULL DEFAULT '',
  `health_status` varchar(16) NOT NULL DEFAULT 'unknown',
  `health_latency_ms` int DEFAULT NULL,
  `last_checked_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_ops_proxy_rules_domain` (`domain`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `passkey_challenges` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `challenge_hash` varchar(64) NOT NULL,
  `expires_at` datetime NOT NULL,
  `used` tinyint(1) NOT NULL DEFAULT '0',
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_passkey_challenges_hash` (`challenge_hash`),
  KEY `ix_passkey_challenges_expires_at` (`expires_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `passkey_credentials` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `user_id` bigint NOT NULL,
  `credential_id` varbinary(255) NOT NULL,
  `public_key` blob NOT NULL,
  `sign_count` int NOT NULL,
  `transports` varchar(255) DEFAULT NULL,
  `name` varchar(64) NOT NULL,
  `aaguid` tinyblob,
  `backup_eligible` tinyint(1) NOT NULL,
  `backup_state` tinyint(1) NOT NULL,
  `is_discoverable` tinyint(1) NOT NULL,
  `attestation_fmt` varchar(32) DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `last_used_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_passkey_credentials_credential_id` (`credential_id`),
  KEY `ix_passkey_credentials_user_id` (`user_id`),
  CONSTRAINT `fk_passkey_credentials_user_id_users` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `pending_2fa_tokens` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `user_id` bigint NOT NULL,
  `token_hash` varchar(64) NOT NULL,
  `attempts` int NOT NULL DEFAULT '0',
  `used` tinyint(1) NOT NULL DEFAULT '0',
  `expires_at` datetime NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_pending_2fa_tokens_token_hash` (`token_hash`),
  KEY `ix_pending_2fa_tokens_user_id` (`user_id`),
  KEY `ix_pending_2fa_tokens_expires_at` (`expires_at`),
  CONSTRAINT `fk_pending_2fa_tokens_user_id_users` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_cron_jobs` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `schedule_type` varchar(16) NOT NULL DEFAULT 'interval',
  `interval_minutes` int NOT NULL DEFAULT '60',
  `daily_hour` int NOT NULL DEFAULT '8',
  `daily_minute` int NOT NULL DEFAULT '0',
  `method` varchar(10) NOT NULL DEFAULT 'GET',
  `url` varchar(1000) NOT NULL,
  `headers_json` text NOT NULL,
  `body` text NOT NULL,
  `timeout_secs` int NOT NULL DEFAULT '15',
  `expected_status` int NOT NULL DEFAULT '200',
  `notify_on_failure` tinyint(1) NOT NULL DEFAULT '1',
  `last_run_at` datetime DEFAULT NULL,
  `last_status` varchar(16) NOT NULL DEFAULT 'pending',
  `last_http_code` int DEFAULT NULL,
  `last_duration_ms` int DEFAULT NULL,
  `last_error` varchar(500) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_cron_logs` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `job_id` bigint NOT NULL,
  `trigger` varchar(16) NOT NULL DEFAULT 'schedule',
  `success` tinyint(1) NOT NULL,
  `http_code` int DEFAULT NULL,
  `duration_ms` int NOT NULL DEFAULT '0',
  `response_snippet` varchar(500) NOT NULL DEFAULT '',
  `error_message` varchar(500) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_platform_cron_logs_job_id` (`job_id`),
  KEY `ix_platform_cron_logs_created_at` (`created_at`),
  CONSTRAINT `fk_platform_cron_logs_job_id_platform_cron_jobs` FOREIGN KEY (`job_id`) REFERENCES `platform_cron_jobs` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_file_drops` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `token` varchar(32) NOT NULL,
  `filename` varchar(255) NOT NULL,
  `storage_relpath` varchar(500) NOT NULL,
  `content_type` varchar(120) NOT NULL DEFAULT 'application/octet-stream',
  `size_bytes` bigint NOT NULL,
  `sha256` varchar(64) NOT NULL,
  `password_hash` varchar(128) DEFAULT NULL,
  `max_downloads` int DEFAULT NULL,
  `downloads` int NOT NULL DEFAULT '0',
  `expires_at` datetime DEFAULT NULL,
  `remark` varchar(255) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_platform_file_drops_token` (`token`),
  KEY `ix_platform_file_drops_expires_at` (`expires_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_pastes` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `slug` varchar(32) NOT NULL,
  `title` varchar(120) NOT NULL DEFAULT '',
  `language` varchar(32) NOT NULL DEFAULT 'text',
  `content_encrypted` text NOT NULL,
  `password_hash` varchar(128) DEFAULT NULL,
  `burn_after_read` tinyint(1) NOT NULL DEFAULT '0',
  `max_views` int DEFAULT NULL,
  `views` int NOT NULL DEFAULT '0',
  `expires_at` datetime DEFAULT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_platform_pastes_slug` (`slug`),
  KEY `ix_platform_pastes_expires_at` (`expires_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_portal_items` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `description` varchar(255) NOT NULL DEFAULT '',
  `url` varchar(1000) NOT NULL,
  `icon` varchar(32) NOT NULL DEFAULT 'globe',
  `category` varchar(40) NOT NULL DEFAULT '常用服务',
  `visibility` varchar(16) NOT NULL DEFAULT 'public',
  `open_in_new_tab` tinyint(1) NOT NULL DEFAULT '1',
  `health_check_url` varchar(500) NOT NULL DEFAULT '',
  `health_status` varchar(16) NOT NULL DEFAULT 'unknown',
  `health_latency_ms` int DEFAULT NULL,
  `last_checked_at` datetime DEFAULT NULL,
  `sort_order` int NOT NULL DEFAULT '0',
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_redirects` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `domain` varchar(255) NOT NULL DEFAULT '',
  `source_path` varchar(255) NOT NULL,
  `target_url` varchar(1000) NOT NULL,
  `status_code` int NOT NULL DEFAULT '302',
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `hits` bigint NOT NULL DEFAULT '0',
  `remark` varchar(255) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_short_links` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `code` varchar(32) NOT NULL,
  `target_url` varchar(2000) NOT NULL,
  `title` varchar(120) NOT NULL DEFAULT '',
  `clicks` bigint NOT NULL DEFAULT '0',
  `max_clicks` int DEFAULT NULL,
  `expires_at` datetime DEFAULT NULL,
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_platform_short_links_code` (`code`),
  KEY `ix_platform_short_links_expires_at` (`expires_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `platform_static_sites` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `slug` varchar(64) NOT NULL,
  `domain` varchar(255) DEFAULT NULL,
  `mount_mode` varchar(16) NOT NULL DEFAULT 'both',
  `enabled` tinyint(1) NOT NULL DEFAULT '1',
  `spa_fallback` tinyint(1) NOT NULL DEFAULT '1',
  `autoindex` tinyint(1) NOT NULL DEFAULT '0',
  `require_auth` tinyint(1) NOT NULL DEFAULT '0',
  `index_file` varchar(64) NOT NULL DEFAULT 'index.html',
  `cache_assets` tinyint(1) NOT NULL DEFAULT '1',
  `file_count` int NOT NULL DEFAULT '0',
  `total_bytes` bigint NOT NULL DEFAULT '0',
  `last_deployed_at` datetime DEFAULT NULL,
  `remark` varchar(255) NOT NULL DEFAULT '',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_platform_static_sites_slug` (`slug`),
  UNIQUE KEY `uq_platform_static_sites_domain` (`domain`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `post_revisions` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `post_id` bigint NOT NULL,
  `title` varchar(255) NOT NULL,
  `snapshot` longtext NOT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_post_revisions_post_id_id` (`post_id`,`id`),
  CONSTRAINT `fk_post_revisions_post_id_posts` FOREIGN KEY (`post_id`) REFERENCES `posts` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `post_tags` (
  `post_id` bigint NOT NULL,
  `tag_id` bigint NOT NULL,
  PRIMARY KEY (`post_id`,`tag_id`),
  KEY `fk_post_tags_tag_id_tags` (`tag_id`),
  CONSTRAINT `fk_post_tags_post_id_posts` FOREIGN KEY (`post_id`) REFERENCES `posts` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_post_tags_tag_id_tags` FOREIGN KEY (`tag_id`) REFERENCES `tags` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `posts` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `title` varchar(255) NOT NULL,
  `slug` varchar(255) NOT NULL,
  `summary` varchar(500) DEFAULT NULL,
  `content` longtext NOT NULL,
  `cover` varchar(255) DEFAULT NULL,
  `category_id` bigint DEFAULT NULL,
  `status` tinyint NOT NULL,
  `published_at` datetime DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  `views` bigint NOT NULL DEFAULT '0',
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_posts_slug` (`slug`),
  KEY `ix_posts_category_id` (`category_id`),
  KEY `ix_posts_status_published_at` (`status`,`published_at`),
  CONSTRAINT `fk_posts_category_id_categories` FOREIGN KEY (`category_id`) REFERENCES `categories` (`id`) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `post_aliases` (
  id bigint NOT NULL AUTO_INCREMENT PRIMARY KEY,
  slug varchar(255) NOT NULL UNIQUE,
  post_id bigint NOT NULL,
  created_at datetime NOT NULL,
  CONSTRAINT fk_alias_post FOREIGN KEY (post_id) REFERENCES posts(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `link_stats` (
  day_utc date NOT NULL,
  link_id bigint NOT NULL,
  outcome varchar(16) NOT NULL,
  source varchar(16) NOT NULL,
  hits bigint NOT NULL,
  PRIMARY KEY (day_utc, link_id, outcome, source),
  CONSTRAINT fk_stats_link FOREIGN KEY (link_id) REFERENCES platform_short_links(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `proctor_events` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `submission_id` bigint NOT NULL,
  `event_type` varchar(32) NOT NULL,
  `payload` json DEFAULT NULL,
  `occurred_at` datetime DEFAULT NULL,
  `server_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_proctor_events_event_type` (`event_type`),
  KEY `ix_proctor_events_submission_id` (`submission_id`),
  KEY `ix_proctor_events_submission_event` (`submission_id`,`event_type`),
  CONSTRAINT `fk_proctor_events_submission_id_exam_submissions` FOREIGN KEY (`submission_id`) REFERENCES `exam_submissions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `proctor_snapshots` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `submission_id` bigint NOT NULL,
  `file_path` varchar(255) NOT NULL,
  `file_size` int DEFAULT NULL,
  `captured_at` datetime NOT NULL,
  `ip` varchar(64) DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_proctor_snapshots_submission_id` (`submission_id`),
  KEY `ix_proctor_snapshots_captured_at` (`captured_at`),
  CONSTRAINT `fk_proctor_snapshots_submission_id_exam_submissions` FOREIGN KEY (`submission_id`) REFERENCES `exam_submissions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `question_stats` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `exam_id` bigint NOT NULL,
  `question_id` bigint NOT NULL,
  `answered_count` int NOT NULL,
  `correct_count` int NOT NULL,
  `avg_score_rate` decimal(5,2) DEFAULT NULL,
  `discrimination` decimal(5,2) DEFAULT NULL,
  `computed_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_question_stats_exam_question` (`exam_id`,`question_id`),
  KEY `fk_question_stats_question_id_exam_questions` (`question_id`),
  KEY `ix_question_stats_exam_id` (`exam_id`),
  CONSTRAINT `fk_question_stats_exam_id_exams` FOREIGN KEY (`exam_id`) REFERENCES `exams` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_question_stats_question_id_exam_questions` FOREIGN KEY (`question_id`) REFERENCES `exam_questions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `recovery_codes` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `user_id` bigint NOT NULL,
  `code_hash` varchar(128) NOT NULL,
  `used` tinyint(1) NOT NULL,
  `used_at` datetime DEFAULT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_recovery_codes_user_id` (`user_id`),
  CONSTRAINT `fk_recovery_codes_user_id_users` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `sessions` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `user_id` bigint NOT NULL,
  `token_hash` varchar(128) NOT NULL,
  `expires_at` datetime NOT NULL,
  `created_at` datetime NOT NULL,
  `user_agent` varchar(400) DEFAULT NULL,
  `ip_address` varchar(64) DEFAULT NULL,
  `last_seen_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_sessions_token_hash` (`token_hash`),
  KEY `ix_sessions_user_id` (`user_id`),
  KEY `ix_sessions_expires_at` (`expires_at`),
  KEY `ix_sessions_created_at` (`created_at`),
  CONSTRAINT `fk_sessions_user_id_users` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `shares` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `content` text NOT NULL,
  `images` json DEFAULT NULL,
  `mood` varchar(32) DEFAULT NULL,
  `created_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `shell_snippets` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `command` text NOT NULL,
  `category` varchar(40) NOT NULL DEFAULT '自定义',
  `sort_order` int NOT NULL DEFAULT '0',
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `site_config` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `site_name` varchar(64) NOT NULL,
  `tagline` varchar(255) DEFAULT NULL,
  `hero_images` json DEFAULT NULL,
  `about_content` text,
  `footer_text` varchar(255) DEFAULT NULL,
  `social_links` json DEFAULT NULL,
  `icp_enabled` tinyint(1) NOT NULL,
  `icp_number` varchar(64) DEFAULT NULL,
  `icp_link` varchar(255) DEFAULT NULL,
  `police_enabled` tinyint(1) NOT NULL,
  `police_number` varchar(64) DEFAULT NULL,
  `police_link` varchar(255) DEFAULT NULL,
  `police_icon` varchar(255) DEFAULT NULL,
  `updated_at` datetime NOT NULL,
  `theme` json DEFAULT NULL,
  `favicon` varchar(255) DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ssh_hosts` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(100) NOT NULL,
  `host` varchar(255) NOT NULL,
  `port` int NOT NULL DEFAULT '22',
  `username` varchar(100) NOT NULL DEFAULT 'root',
  `auth_type` varchar(16) NOT NULL DEFAULT 'password',
  `secret_encrypted` text,
  `passphrase_encrypted` text,
  `host_key_fingerprint` varchar(128) DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  `jump_host_id` bigint DEFAULT NULL,
  `group_name` varchar(40) NOT NULL DEFAULT '默认',
  PRIMARY KEY (`id`),
  KEY `ix_ssh_hosts_updated_at` (`updated_at`),
  KEY `fk_ssh_hosts_jump_host_id_ssh_hosts` (`jump_host_id`),
  CONSTRAINT `fk_ssh_hosts_jump_host_id_ssh_hosts` FOREIGN KEY (`jump_host_id`) REFERENCES `ssh_hosts` (`id`) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ssl_acme_accounts` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `ca_provider` varchar(32) NOT NULL,
  `directory_url` varchar(500) NOT NULL,
  `email` varchar(190) NOT NULL DEFAULT '',
  `account_url` varchar(500) DEFAULT NULL,
  `account_key_encrypted` mediumtext,
  `eab_kid` varchar(255) DEFAULT NULL,
  `eab_hmac_encrypted` text,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ix_ssl_acme_accounts_name` (`name`),
  KEY `ix_ssl_acme_accounts_ca_provider` (`ca_provider`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ssl_certificates` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(120) NOT NULL,
  `primary_domain` varchar(255) NOT NULL,
  `domains_json` text NOT NULL,
  `source` varchar(16) NOT NULL DEFAULT 'acme',
  `key_type` varchar(16) NOT NULL DEFAULT 'ec256',
  `status` varchar(16) NOT NULL DEFAULT 'pending',
  `dns_account_id` bigint DEFAULT NULL,
  `acme_account_id` bigint DEFAULT NULL,
  `auto_renew` tinyint(1) NOT NULL DEFAULT '1',
  `renew_before_days` int NOT NULL DEFAULT '30',
  `auto_deploy` tinyint(1) NOT NULL DEFAULT '1',
  `deploy_subdir` varchar(128) NOT NULL,
  `trigger_reload` tinyint(1) NOT NULL DEFAULT '1',
  `issuer` varchar(255) DEFAULT NULL,
  `serial_number` varchar(128) DEFAULT NULL,
  `fingerprint_sha256` varchar(128) DEFAULT NULL,
  `not_before` datetime DEFAULT NULL,
  `not_after` datetime DEFAULT NULL,
  `fullchain_pem` mediumtext,
  `privkey_encrypted` mediumtext,
  `last_issued_at` datetime DEFAULT NULL,
  `last_deployed_at` datetime DEFAULT NULL,
  `last_error` text,
  `last_log` mediumtext,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `fk_ssl_certificates_acme_account_id_ssl_acme_accounts` (`acme_account_id`),
  KEY `fk_ssl_certificates_dns_account_id_ssl_dns_accounts` (`dns_account_id`),
  KEY `ix_ssl_certificates_not_after` (`not_after`),
  KEY `ix_ssl_certificates_primary_domain` (`primary_domain`),
  KEY `ix_ssl_certificates_status` (`status`),
  CONSTRAINT `fk_ssl_certificates_acme_account_id_ssl_acme_accounts` FOREIGN KEY (`acme_account_id`) REFERENCES `ssl_acme_accounts` (`id`) ON DELETE RESTRICT,
  CONSTRAINT `fk_ssl_certificates_dns_account_id_ssl_dns_accounts` FOREIGN KEY (`dns_account_id`) REFERENCES `ssl_dns_accounts` (`id`) ON DELETE RESTRICT
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `ssl_dns_accounts` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(80) NOT NULL,
  `provider` varchar(32) NOT NULL,
  `credentials_encrypted` mediumtext NOT NULL,
  `remark` varchar(255) NOT NULL DEFAULT '',
  `last_verified_at` datetime DEFAULT NULL,
  `last_verify_error` text,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ix_ssl_dns_accounts_name` (`name`),
  KEY `ix_ssl_dns_accounts_provider` (`provider`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `tags` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `name` varchar(64) NOT NULL,
  `slug` varchar(64) NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_tags_slug` (`slug`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `todos` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `title` varchar(255) NOT NULL,
  `description` text,
  `due_at` datetime DEFAULT NULL,
  `priority` tinyint NOT NULL,
  `status` tinyint NOT NULL,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_todos_due_at` (`due_at`),
  KEY `ix_todos_status_due` (`status`,`due_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `totp_secrets` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `user_id` bigint NOT NULL,
  `secret_encrypted` varbinary(255) NOT NULL,
  `confirmed` tinyint(1) NOT NULL,
  `created_at` datetime NOT NULL,
  `last_used_timestep` bigint DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `ix_totp_secrets_user_id` (`user_id`),
  CONSTRAINT `fk_totp_secrets_user_id_users` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `users` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `username` varchar(64) NOT NULL,
  `display_name` varchar(64) NOT NULL,
  `created_at` datetime NOT NULL,
  `password_hash` varchar(255) DEFAULT NULL,
  `failed_login_count` int NOT NULL DEFAULT '0',
  `locked_until` datetime DEFAULT NULL,
  `password_changed_at` datetime DEFAULT NULL,
  `singleton` smallint NOT NULL DEFAULT '1',
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_users_username` (`username`),
  UNIQUE KEY `uq_users_singleton` (`singleton`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `webdav_configs` (
  `id` int NOT NULL,
  `enabled` tinyint(1) NOT NULL DEFAULT '0',
  `url` varchar(500) NOT NULL,
  `username` varchar(128) NOT NULL,
  `password_encrypted` text,
  `remote_dir` varchar(255) NOT NULL DEFAULT '/qingci-backup',
  `auto_interval_hours` int NOT NULL DEFAULT '24',
  `auto_mode` varchar(16) NOT NULL DEFAULT 'incremental',
  `full_every_n` int NOT NULL DEFAULT '7',
  `retention_count` int NOT NULL DEFAULT '14',
  `include_uploads` tinyint(1) NOT NULL DEFAULT '1',
  `verify_tls` tinyint(1) NOT NULL DEFAULT '1',
  `last_backup_at` datetime DEFAULT NULL,
  `last_error` text,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  `preferred_hour` int DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `wrong_questions` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `question_id` bigint NOT NULL,
  `learner_key` varchar(64) NOT NULL,
  `wrong_count` int NOT NULL DEFAULT '1',
  `stage` int NOT NULL DEFAULT '0',
  `next_review_at` datetime DEFAULT NULL,
  `last_wrong_at` datetime NOT NULL,
  `last_correct_at` datetime DEFAULT NULL,
  `created_at` datetime NOT NULL,
  `updated_at` datetime NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_wrong_questions_question_learner` (`question_id`,`learner_key`),
  KEY `ix_wrong_questions_learner` (`learner_key`),
  CONSTRAINT `fk_wrong_questions_question_id_exam_questions` FOREIGN KEY (`question_id`) REFERENCES `exam_questions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;


CREATE TABLE `post_comments` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `post_id` bigint NOT NULL,
  `nickname` varchar(32) NOT NULL,
  `email_encrypted` text NOT NULL,
  `body` text NOT NULL,
  `fingerprint` char(64) CHARACTER SET ascii NOT NULL,
  `status` tinyint NOT NULL DEFAULT 0,
  `created_at` datetime NOT NULL,
  `reviewed_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_comment_duplicate` (`post_id`,`fingerprint`),
  KEY `ix_comments_post_status` (`post_id`,`status`,`id`),
  KEY `ix_comments_queue` (`status`,`id`),
  CONSTRAINT `fk_comments_post` FOREIGN KEY (`post_id`) REFERENCES `posts` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE TABLE `page_visits` (
  `day` date NOT NULL,
  `page` varchar(24) CHARACTER SET ascii NOT NULL,
  `post_id` bigint NOT NULL DEFAULT 0,
  `visitor` binary(16) NOT NULL,
  `views` bigint NOT NULL DEFAULT 1,
  PRIMARY KEY (`day`,`page`,`post_id`,`visitor`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
INSERT INTO `site_config` VALUES (1,'qingci-web','记录与输出','[]','','© qingci-web','[]',0,NULL,'https://beian.miit.gov.cn/',0,NULL,NULL,NULL,UTC_TIMESTAMP(),NULL,NULL);
CREATE TABLE `ai_providers` (
  id bigint NOT NULL AUTO_INCREMENT PRIMARY KEY,
  name varchar(64) NOT NULL UNIQUE,
  provider_type varchar(24) NOT NULL,
  base_url varchar(512) NOT NULL,
  api_key_encrypted text NOT NULL,
  timeout_sec int NOT NULL,
  enabled tinyint(1) NOT NULL,
  notes varchar(500) NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE `ai_routes` (
  id bigint NOT NULL AUTO_INCREMENT PRIMARY KEY,
  alias varchar(80) CHARACTER SET ascii COLLATE ascii_bin NOT NULL UNIQUE,
  provider_id bigint NOT NULL,
  upstream_model varchar(160) NOT NULL,
  system_prompt text NOT NULL,
  default_max_tokens int DEFAULT NULL,
  default_temperature double DEFAULT NULL,
  is_default tinyint(1) NOT NULL,
  enabled tinyint(1) NOT NULL,
  FOREIGN KEY (provider_id) REFERENCES ai_providers(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE `ai_keys` (
  id bigint NOT NULL AUTO_INCREMENT PRIMARY KEY,
  name varchar(80) NOT NULL,
  digest char(64) CHARACTER SET ascii NOT NULL UNIQUE,
  prefix varchar(16) NOT NULL,
  route_ids text NOT NULL,
  rate_limit_rpm int NOT NULL,
  enabled tinyint(1) NOT NULL,
  created_at datetime NOT NULL,
  last_used_at datetime DEFAULT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE `ai_usage` (
  id bigint NOT NULL AUTO_INCREMENT PRIMARY KEY,
  client varchar(96) NOT NULL,
  alias varchar(80) NOT NULL,
  provider varchar(64) NOT NULL,
  status int NOT NULL,
  streaming tinyint(1) NOT NULL,
  latency_ms int NOT NULL,
  prompt_tokens bigint NOT NULL,
  completion_tokens bigint NOT NULL,
  ip varchar(64) NOT NULL,
  created_at datetime NOT NULL,
  KEY ix_ai_usage_date(created_at),
  KEY ix_ai_usage_alias(alias,id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
INSERT INTO `alembic_version` VALUES ('qc_20261228_01');
