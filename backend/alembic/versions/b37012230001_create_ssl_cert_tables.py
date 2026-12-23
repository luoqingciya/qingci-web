"""Create SSL certificates, DNS accounts, and ACME accounts tables."""

from __future__ import annotations

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import mysql

revision = "b37012230001"
down_revision = "a26012190001"
branch_labels = None
depends_on = None

_LongText = sa.Text().with_variant(mysql.MEDIUMTEXT(), "mysql")


def upgrade() -> None:
    op.create_table(
        "ssl_dns_accounts",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("provider", sa.String(length=32), nullable=False),
        sa.Column("credentials_encrypted", _LongText, nullable=False),
        sa.Column("remark", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("last_verified_at", sa.DateTime(), nullable=True),
        sa.Column("last_verify_error", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index(op.f("ix_ssl_dns_accounts_name"), "ssl_dns_accounts", ["name"], unique=True)
    op.create_index(
        op.f("ix_ssl_dns_accounts_provider"), "ssl_dns_accounts", ["provider"], unique=False
    )

    op.create_table(
        "ssl_acme_accounts",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("ca_provider", sa.String(length=32), nullable=False),
        sa.Column("directory_url", sa.String(length=500), nullable=False),
        sa.Column("email", sa.String(length=190), server_default=sa.text("''"), nullable=False),
        sa.Column("account_url", sa.String(length=500), nullable=True),
        sa.Column("account_key_encrypted", _LongText, nullable=True),
        sa.Column("eab_kid", sa.String(length=255), nullable=True),
        sa.Column("eab_hmac_encrypted", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index(
        op.f("ix_ssl_acme_accounts_ca_provider"), "ssl_acme_accounts", ["ca_provider"], unique=False
    )
    op.create_index(op.f("ix_ssl_acme_accounts_name"), "ssl_acme_accounts", ["name"], unique=True)

    op.create_table(
        "ssl_certificates",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=120), nullable=False),
        sa.Column("primary_domain", sa.String(length=255), nullable=False),
        sa.Column("domains_json", sa.Text(), nullable=False),
        sa.Column("source", sa.String(length=16), server_default="acme", nullable=False),
        sa.Column("key_type", sa.String(length=16), server_default="ec256", nullable=False),
        sa.Column("status", sa.String(length=16), server_default="pending", nullable=False),
        sa.Column("dns_account_id", sa.BigInteger(), nullable=True),
        sa.Column("acme_account_id", sa.BigInteger(), nullable=True),
        sa.Column("auto_renew", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("renew_before_days", sa.Integer(), server_default=sa.text("30"), nullable=False),
        sa.Column("auto_deploy", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("deploy_subdir", sa.String(length=128), nullable=False),
        sa.Column("trigger_reload", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("issuer", sa.String(length=255), nullable=True),
        sa.Column("serial_number", sa.String(length=128), nullable=True),
        sa.Column("fingerprint_sha256", sa.String(length=128), nullable=True),
        sa.Column("not_before", sa.DateTime(), nullable=True),
        sa.Column("not_after", sa.DateTime(), nullable=True),
        sa.Column("fullchain_pem", _LongText, nullable=True),
        sa.Column("privkey_encrypted", _LongText, nullable=True),
        sa.Column("last_issued_at", sa.DateTime(), nullable=True),
        sa.Column("last_deployed_at", sa.DateTime(), nullable=True),
        sa.Column("last_error", sa.Text(), nullable=True),
        sa.Column("last_log", _LongText, nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.ForeignKeyConstraint(
            ["acme_account_id"], ["ssl_acme_accounts.id"], ondelete="RESTRICT"
        ),
        sa.ForeignKeyConstraint(["dns_account_id"], ["ssl_dns_accounts.id"], ondelete="RESTRICT"),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index(
        op.f("ix_ssl_certificates_not_after"), "ssl_certificates", ["not_after"], unique=False
    )
    op.create_index(
        op.f("ix_ssl_certificates_primary_domain"),
        "ssl_certificates",
        ["primary_domain"],
        unique=False,
    )
    op.create_index(op.f("ix_ssl_certificates_status"), "ssl_certificates", ["status"], unique=False)


def downgrade() -> None:
    op.drop_index(op.f("ix_ssl_certificates_status"), table_name="ssl_certificates")
    op.drop_index(op.f("ix_ssl_certificates_primary_domain"), table_name="ssl_certificates")
    op.drop_index(op.f("ix_ssl_certificates_not_after"), table_name="ssl_certificates")
    op.drop_table("ssl_certificates")

    op.drop_index(op.f("ix_ssl_acme_accounts_name"), table_name="ssl_acme_accounts")
    op.drop_index(op.f("ix_ssl_acme_accounts_ca_provider"), table_name="ssl_acme_accounts")
    op.drop_table("ssl_acme_accounts")

    op.drop_index(op.f("ix_ssl_dns_accounts_provider"), table_name="ssl_dns_accounts")
    op.drop_index(op.f("ix_ssl_dns_accounts_name"), table_name="ssl_dns_accounts")
    op.drop_table("ssl_dns_accounts")
