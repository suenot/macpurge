// Tauri API wrappers

import { invoke, listen, IS_DEMO, type UnlistenFn } from './bridge';
import type {
  DiskInfo,
  DisksChangedPayload,
  ScanResult,
  CleanResult,
  ConfigResponse,
  FolderAccess,
  AppInfo,
  PackageScanResult,
  CleanStartedPayload,
  CleanProgressPayload,
  CleanCompletedPayload,
  SystemScanResult,
  DevToolScanResult,
  AiModelScanResult,
  ScheduleStatus,
  ScheduleTasks,
  ScheduleRunResult,
  ArchivedProjectEntry,
  ProjectSizePayload,
  ArchiveOutcome,
  ArchiveProgressPayload,
  ArchiveStatusResponse,
  ArchiveConfigResponse,
  ArchiveConfigInput,
  ProjectTreeEntry,
  GroupSizePayload,
  GitStatusPayload,
  PushRemoteResult,
  UsageNode,
  UsageScanProgress,
} from './types';

// Disk commands
export async function getUserDisks(): Promise<DiskInfo[]> {
  return invoke<DiskInfo[]>('get_user_disks');
}

export function onDisksChanged(callback: (payload: DisksChangedPayload) => void): Promise<UnlistenFn> {
  return listen<DisksChangedPayload>('disks-changed', (event) => callback(event.payload));
}

// Scan commands
export async function scanDev(): Promise<ScanResult[]> {
  return invoke<ScanResult[]>('scan_dev');
}

// Clean commands
export async function cleanArtifacts(paths: string[]): Promise<CleanResult> {
  return invoke<CleanResult>('clean_artifacts', { paths });
}

/** Clean one path and return the bytes it freed. */
export async function cleanPath(path: string): Promise<number> {
  return invoke<number>('clean_path', { path });
}

export async function cancelCleanup(): Promise<boolean> {
  return invoke<boolean>('cancel_cleanup');
}

// Config commands
export async function getConfig(): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('get_config');
}

export async function addProjectDir(path: string): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('add_project_dir', { path });
}

export async function removeProjectDir(path: string): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('remove_project_dir', { path });
}

export async function addExcludedDir(path: string): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('add_excluded_dir', { path });
}

export async function removeExcludedDir(path: string): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('remove_excluded_dir', { path });
}

export async function setOnboardingCompleted(value: boolean): Promise<void> {
  return invoke('set_onboarding_completed', { value });
}

export async function setArchiveDir(path: string): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('set_archive_dir', { path });
}

export async function clearArchiveDir(): Promise<ConfigResponse> {
  return invoke<ConfigResponse>('clear_archive_dir');
}

// Permission commands
export async function checkFullDiskAccess(): Promise<boolean> {
  return invoke<boolean>('check_full_disk_access');
}

export async function openFullDiskAccessSettings(): Promise<void> {
  return invoke('open_full_disk_access_settings');
}

export async function requestStandardFolders(): Promise<FolderAccess[]> {
  return invoke<FolderAccess[]>('request_standard_folders');
}

// App commands
export async function listApps(): Promise<AppInfo[]> {
  return invoke<AppInfo[]>('list_apps');
}

export async function getAppSizes(appName: string, bundleId: string | null): Promise<{ app_name: string; data_size_bytes: number; cache_size_bytes: number }> {
  return invoke('get_app_sizes', { appName, bundleId });
}

export async function trashApp(path: string): Promise<void> {
  return invoke('trash_app', { path });
}

// Package manager commands
export async function scanPackages(): Promise<PackageScanResult> {
  return invoke<PackageScanResult>('scan_packages');
}

// Event listeners
export function onTriggerScan(callback: () => void): Promise<UnlistenFn> {
  return listen('trigger-scan', callback);
}

export function onCleanStarted(callback: (payload: CleanStartedPayload) => void): Promise<UnlistenFn> {
  return listen<CleanStartedPayload>('clean-started', (event) => callback(event.payload));
}

export function onCleanProgress(callback: (payload: CleanProgressPayload) => void): Promise<UnlistenFn> {
  return listen<CleanProgressPayload>('clean-progress', (event) => callback(event.payload));
}

export function onCleanCompleted(callback: (payload: CleanCompletedPayload) => void): Promise<UnlistenFn> {
  return listen<CleanCompletedPayload>('clean-completed', (event) => callback(event.payload));
}

// System commands
export async function scanSystem(): Promise<SystemScanResult> {
  return invoke<SystemScanResult>('scan_system');
}

export async function cleanSystemCategory(category: string): Promise<CleanResult> {
  return invoke<CleanResult>('clean_system_category', { category });
}

// DevTools commands
export async function scanDevtools(): Promise<DevToolScanResult> {
  return invoke<DevToolScanResult>('scan_devtools');
}

// AI model commands
export async function scanAiModels(): Promise<AiModelScanResult> {
  return invoke<AiModelScanResult>('scan_ai_models');
}

// Schedule commands
export async function getScheduleStatus(): Promise<ScheduleStatus> {
  return invoke<ScheduleStatus>('get_schedule_status_cmd');
}

export async function enableSchedule(cron: string, tasks: ScheduleTasks): Promise<void> {
  return invoke('enable_schedule_cmd', { cron, tasks });
}

export async function disableSchedule(): Promise<void> {
  return invoke('disable_schedule_cmd');
}

export async function runScheduleNow(): Promise<ScheduleRunResult> {
  return invoke<ScheduleRunResult>('run_schedule_now');
}

// Project commands
export async function listProjectsTree(): Promise<ProjectTreeEntry[]> {
  return invoke<ProjectTreeEntry[]>('list_projects_tree');
}

export async function calculateGroupSize(path: string): Promise<void> {
  return invoke('calculate_group_size', { path });
}

export async function calculateProjectSize(path: string): Promise<void> {
  return invoke('calculate_project_size', { path });
}

export async function archiveProjects(paths: string[]): Promise<ArchiveOutcome> {
  return invoke<ArchiveOutcome>('archive_projects', { paths });
}

export async function listArchivedProjects(): Promise<ArchivedProjectEntry[]> {
  return invoke<ArchivedProjectEntry[]>('list_archived_projects');
}

export async function restoreProjects(archivedPaths: string[]): Promise<ArchiveOutcome> {
  return invoke<ArchiveOutcome>('restore_projects', { archivedPaths });
}

export async function getArchiveStatus(): Promise<ArchiveStatusResponse> {
  return invoke<ArchiveStatusResponse>('get_archive_status');
}

export async function getArchiveConfig(): Promise<ArchiveConfigResponse> {
  return invoke<ArchiveConfigResponse>('get_archive_config');
}

export async function saveArchiveConfig(archiveConfig: ArchiveConfigInput): Promise<void> {
  return invoke('save_archive_config', { archiveConfig });
}

// Project management
export async function deleteProject(path: string): Promise<void> {
  return invoke('delete_project', { path });
}

export async function openProjectInFinder(path: string): Promise<void> {
  return invoke('open_project_in_finder', { path });
}

// Project event listeners
export function onProjectSizeCalculated(callback: (payload: ProjectSizePayload) => void): Promise<UnlistenFn> {
  return listen<ProjectSizePayload>('project-size-calculated', (event) => callback(event.payload));
}

export function onGroupSizeCalculated(callback: (payload: GroupSizePayload) => void): Promise<UnlistenFn> {
  return listen<GroupSizePayload>('group-size-calculated', (event) => callback(event.payload));
}

export function onArchiveProgress(callback: (payload: ArchiveProgressPayload) => void): Promise<UnlistenFn> {
  return listen<ArchiveProgressPayload>('archive-progress', (event) => callback(event.payload));
}

// Git commands
export async function checkGitStatus(path: string): Promise<void> {
  return invoke('check_git_status', { path });
}

export async function autoCommitProject(path: string): Promise<string> {
  return invoke<string>('auto_commit_project', { path });
}

export async function pushProjectAll(path: string): Promise<PushRemoteResult[]> {
  return invoke<PushRemoteResult[]>('push_project_all', { path });
}

export function onProjectGitStatus(callback: (payload: GitStatusPayload) => void): Promise<UnlistenFn> {
  return listen<GitStatusPayload>('project-git-status', (event) => callback(event.payload));
}

// Disk usage (sunburst) commands
export async function scanUsage(path: string, onDisk: boolean): Promise<UsageNode> {
  return invoke<UsageNode>('scan_usage', { path, onDisk });
}

export async function getUsageSubtree(path: string): Promise<UsageNode> {
  return invoke<UsageNode>('get_usage_subtree', { path });
}

export async function cancelUsageScan(): Promise<boolean> {
  return invoke<boolean>('cancel_usage_scan');
}

export async function trashUsageItem(path: string): Promise<number> {
  return invoke<number>('trash_usage_item', { path });
}

export async function revealInFinder(path: string): Promise<void> {
  return invoke('reveal_in_finder', { path });
}

export async function getHomeDir(): Promise<string> {
  return invoke<string>('get_home_dir');
}

export function onUsageScanProgress(callback: (p: UsageScanProgress) => void): Promise<UnlistenFn> {
  return listen<UsageScanProgress>('usage-scan-progress', (event) => callback(event.payload));
}

// Helper to check if running in Tauri
export function isTauri(): boolean {
  return IS_DEMO || (typeof window !== 'undefined' && '__TAURI__' in window);
}

// CLI install
export interface CliStatus {
  installed: boolean;
  path: string | null;
  version: string | null;
  on_path: boolean;
  bundled: boolean;
}

export async function getCliStatus(): Promise<CliStatus> {
  return invoke<CliStatus>('get_cli_status');
}

export async function installCli(): Promise<CliStatus> {
  return invoke<CliStatus>('install_cli');
}