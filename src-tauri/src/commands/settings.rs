use std::collections::HashMap;

use tauri::State;

use crate::AppState;

#[tauri::command]
pub fn settings_get_all(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    state.storage.get_all_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    state
        .storage
        .set_setting(&key, &value)
        .map_err(|e| e.to_string())
}
