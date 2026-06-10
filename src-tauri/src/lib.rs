pub mod disk;
pub mod error;
pub mod ext4;
pub mod commands;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::list_linux_partitions,
            commands::list_directory,
            commands::copy_files,
            commands::read_file_chunk,
            commands::get_desktop_path,
            commands::diagnose,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
