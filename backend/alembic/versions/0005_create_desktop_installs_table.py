"""create desktop_installs table

Revision ID: 0005
Revises: 0004
Create Date: 2026-12-09 17:30:00.000000

"""
from typing import Sequence, Union

from alembic import op
import sqlalchemy as sa


# revision identifiers, used by Alembic.
revision: str = "0005"
down_revision: Union[str, None] = "0004"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    conn = op.get_bind()
    inspector = sa.inspect(conn)
    if "desktop_installs" in inspector.get_table_names():
        return
    op.create_table(
        "desktop_installs",
        sa.Column("install_id", sa.String(length=36), nullable=False),
        sa.Column("app_version", sa.String(length=32), nullable=False),
        sa.Column("os", sa.String(length=16), nullable=False),
        sa.Column("arch", sa.String(length=16), nullable=False),
        sa.Column("user_id", sa.Integer(), nullable=True),
        sa.Column("pings", sa.Integer(), server_default=sa.text("1"), nullable=False),
        sa.Column("first_seen", sa.TIMESTAMP(), server_default=sa.text("CURRENT_TIMESTAMP"), nullable=False),
        sa.Column("last_seen", sa.TIMESTAMP(), server_default=sa.text("CURRENT_TIMESTAMP"), nullable=False),
        sa.ForeignKeyConstraint(["user_id"], ["users.id"], ondelete="SET NULL"),
        sa.PrimaryKeyConstraint("install_id"),
        mysql_charset="utf8mb4",
    )
    op.create_index("idx_desktop_last_seen", "desktop_installs", ["last_seen"])
    op.create_index("idx_desktop_user", "desktop_installs", ["user_id"])


def downgrade() -> None:
    conn = op.get_bind()
    inspector = sa.inspect(conn)
    if "desktop_installs" in inspector.get_table_names():
        op.drop_table("desktop_installs")
