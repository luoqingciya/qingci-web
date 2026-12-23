"""服务器状态监控响应模型。"""

from __future__ import annotations

from typing import Any

from pydantic import BaseModel


class HostInfo(BaseModel):
    hostname: str
    os_name: str
    os_version: str
    kernel_version: str
    arch: str
    uptime_seconds: int
    boot_time_epoch: int
    process_count: int
    in_container: bool


class CpuInfo(BaseModel):
    brand: str
    physical_cores: int
    logical_cores: int
    frequency_mhz: int
    usage_percent: float
    per_core_percent: list[float]


class LoadAvgInfo(BaseModel):
    one: float
    five: float
    fifteen: float


class MemoryInfo(BaseModel):
    total_bytes: int
    used_bytes: int
    available_bytes: int
    usage_percent: float
    swap_total_bytes: int
    swap_used_bytes: int
    swap_usage_percent: float


class DiskInfo(BaseModel):
    name: str
    mount_point: str
    fs_type: str
    total_bytes: int
    available_bytes: int
    used_bytes: int
    usage_percent: float
    is_removable: bool


class NetworkInfo(BaseModel):
    name: str
    received_bytes: int
    transmitted_bytes: int
    rx_bytes_per_sec: float
    tx_bytes_per_sec: float
    rx_packets: int
    tx_packets: int


class NetworkTotalInfo(BaseModel):
    received_bytes: int
    transmitted_bytes: int
    rx_bytes_per_sec: float
    tx_bytes_per_sec: float


class ProcessInfo(BaseModel):
    pid: int
    name: str
    cpu_percent: float
    memory_bytes: int


class DatabaseStatus(BaseModel):
    status: str
    latency_ms: float | None = None
    table_count: int | None = None
    total_rows: int | None = None
    data_bytes: int | None = None
    index_bytes: int | None = None
    free_bytes: int | None = None
    maintenance_enabled: bool | None = None
    maintenance_interval_hours: int | None = None
    detail: str | None = None


class GatewayStatus(BaseModel):
    status: str
    latency_ms: float | None = None
    url: str


class SslSummary(BaseModel):
    total: int
    active: int
    expiring_soon: int
    expired: int
    failed: int
    cert_dir: str
    reload_hook_configured: bool


class AppRuntimeInfo(BaseModel):
    name: str
    version: str
    env: str
    python_version: str
    process_rss_bytes: int | None = None
    accel: dict[str, Any]


class ServerStatusOut(BaseModel):
    collected_at: str
    host: HostInfo
    cpu: CpuInfo
    load_avg: LoadAvgInfo
    memory: MemoryInfo
    disks: list[DiskInfo]
    networks: list[NetworkInfo]
    network_total: NetworkTotalInfo
    top_processes: list[ProcessInfo]
    app: AppRuntimeInfo
    database: DatabaseStatus
    gateway: GatewayStatus
    ssl: SslSummary
