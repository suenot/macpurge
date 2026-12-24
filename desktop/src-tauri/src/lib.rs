//! MacPurge Desktop Application
//!
//! Tauri 2 application for disk cleanup with system tray support.

mod commands;
mod disk_watcher;
mod tray;

#[cfg(debug_assertions)]
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(commands::usage::UsageCache::default())
        .setup(|app| {
            // Setup system tray
            tray::setup_tray(app)?;

            // Start DiskArbitration watcher for hot-plug events
            disk_watcher::DiskWatcher::new(app.handle().clone()).start();

            // Start background tray updater (reacts to disk events + periodic ticks)
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                tray::start_tray_updater(app_handle);
            });

            // Open devtools in dev mode
            #[cfg(debug_assertions)]
            if let Some(window) = app.get_webview_window("main") {
                window.open_devtools();
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // The app stays in the menu bar, so closing the window only hides it.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::disk::get_user_disks,
            commands::scan::scan_dev,
            commands::clean::clean_artifacts,
            commands::clean::clean_path,
            commands::clean::cancel_cleanup,
            commands::cli_install::get_cli_status,
            commands::cli_install::install_cli,
            commands::config::get_config,
            commands::config::add_project_dir,
            commands::config::remove_project_dir,
            commands::config::set_archive_dir,
            commands::config::clear_archive_dir,
            commands::config::add_excluded_dir,
            commands::config::remove_excluded_dir,
            commands::config::set_onboarding_completed,
            // Permission / onboarding commands
            commands::permissions::check_full_disk_access,
            commands::permissions::open_full_disk_access_settings,
            commands::permissions::request_standard_folders,
            commands::apps::list_apps,
            commands::apps::get_app_sizes,
            commands::apps::trash_app,
            // Package manager commands
            commands::packages::scan_packages,
            // System commands
            commands::system::scan_system,
            commands::system::clean_system_category,
            // DevTools commands
            commands::devtools::scan_devtools,
            // AI model commands
            commands::ai_models::scan_ai_models,
            // Schedule commands
            commands::schedule::get_schedule_status_cmd,
            commands::schedule::enable_schedule_cmd,
            commands::schedule::disable_schedule_cmd,
            commands::schedule::run_schedule_now,
            // Project commands
            commands::projects::list_projects_tree,
            commands::projects::calculate_project_size,
            commands::projects::calculate_group_size,
            commands::projects::archive_projects,
            commands::projects::list_archived_projects,
            commands::projects::restore_projects,
            commands::projects::get_archive_status,
            commands::projects::get_archive_config,
            commands::projects::save_archive_config,
            // Project management commands
            commands::projects::delete_project,
            commands::projects::open_project_in_finder,
            // Git commands
            commands::projects::check_git_status,
            commands::projects::auto_commit_project,
            commands::projects::push_project_all,
            // Disk usage (sunburst) commands
            commands::usage::scan_usage,
            commands::usage::get_usage_subtree,
            commands::usage::cancel_usage_scan,
            commands::usage::trash_usage_item,
            commands::usage::reveal_in_finder,
            commands::usage::get_home_dir,
        ])
        .build(tauri::generate_context!())
        .expect("error while running MacPurge")
        .run(|app, event| {
            // A click on the Dock icon
            if let tauri::RunEvent::Reopen { .. } = event {
                tray::show_main_window(app);
            }
        });
}
