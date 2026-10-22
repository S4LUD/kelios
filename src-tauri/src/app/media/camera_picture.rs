/// Camera-only controls. Persist successfully before publishing to the pipeline.
/// A complete validated snapshot is atomic; no recording/device restart occurs.
#[tauri::command]
async fn set_camera_picture(
    picture: kelios_project::CameraPicture,
    app: tauri::AppHandle,
) -> OpResult<kelios_project::CameraPicture> {
    if !picture.valid() {
        return OpResult::err(
            "Camera adjustments must be between -100 and 100; sharpness between 0 and 100.",
        );
    }
    if !picture.neutral() {
        if let Err(error) = native_feature_access(&app)
            .await
            .require(feature_policy::Feature::AdvancedCamera)
        {
            return OpResult::err(error);
        }
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let mut current = state.15.lock().unwrap();
        let mut updated = current.clone();
        updated.camera_picture = picture;
        if let Err(error) = write_preferences(&app, &updated) {
            return OpResult::err(error);
        }
        *current = updated;
        state.6.write().unwrap().picture = picture;
        OpResult::ok(picture)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("Could not update camera picture: {error}")),
    }
}

#[tauri::command]
async fn set_camera_zoom(percent:u16,app:tauri::AppHandle)->OpResult<u16> {
    if !(100..=300).contains(&percent) {return OpResult::err("Camera zoom must be between 100 and 300 percent.");}
    match tauri::async_runtime::spawn_blocking(move || {
        let state:State<AppState>=app.state();
        let mut current=state.15.lock().unwrap();
        let mut updated=current.clone();
        updated.camera_zoom_percent=percent;
        if let Err(error)=write_preferences(&app,&updated) {return OpResult::err(error);}
        *current=updated;
        state.6.write().unwrap().zoom_percent=percent;
        OpResult::ok(percent)
    }).await {
        Ok(result)=>result,
        Err(error)=>OpResult::err(format!("Could not update camera zoom: {error}")),
    }
}

#[cfg(test)]
mod camera_picture_preferences_tests {
    use super::*;
    #[test]
    fn camera_zoom_bounds_are_validated_without_touching_picture_settings() {
        for zoom in [100,150,300] {
            let preferences=AppPreferences{camera_zoom_percent:zoom,..Default::default()};
            assert!(preferences.camera_picture.neutral());
            assert!(validate_preferences(preferences).is_ok());
        }
        for zoom in [0,99,301,u16::MAX] {
            assert!(validate_preferences(AppPreferences{camera_zoom_percent:zoom,..Default::default()}).is_err());
        }
    }
    #[test]
    fn legacy_preferences_default_to_original_and_camera_edits_round_trip() {
        let mut preferences: AppPreferences = serde_json::from_str("{}").unwrap();
        assert!(preferences.camera_picture.neutral());
        assert_eq!(preferences.camera_zoom_percent,100);
        preferences.camera_zoom_percent=200;
        preferences.camera_picture = kelios_project::CameraPicture {
            filter: kelios_project::CameraFilter::Warm,
            sharpness: 30,
            ..Default::default()
        };
        let encoded = serde_json::to_vec(&preferences).unwrap();
        let restored: AppPreferences = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.camera_picture, preferences.camera_picture);
        assert_eq!(restored.camera_zoom_percent,200);
        assert!(validate_preferences(restored).is_ok());
        preferences.camera_picture.sharpness = 101;
        assert!(validate_preferences(preferences).is_err());
    }
    #[test]
    fn stale_main_autosave_keeps_live_appearance_but_saves_unrelated_edits() {
        let mut submitted = AppPreferences {
            microphone_gain: 125,
            ..Default::default()
        };
        let mut current = AppPreferences {
            camera_background: "image".into(),
            camera_background_path: "brand.png".into(),
            camera_background_name: "Brand".into(),
            camera_mirror: true,
            ..Default::default()
        };
        current.camera_picture.brightness = 25;
        current.camera_zoom_percent=175;
        current.camera_avatar_zoom_percent=225;
        current.camera_avatar_vertical_percent=20;
        preserve_live_camera_appearance(&mut submitted, &current);
        assert_eq!(submitted.camera_picture, current.camera_picture);
        assert_eq!(submitted.camera_zoom_percent,175);
        assert_eq!(submitted.camera_avatar_zoom_percent,225);
        assert_eq!(submitted.camera_avatar_vertical_percent,20);
        assert_eq!(submitted.camera_background, current.camera_background);
        assert_eq!(
            submitted.camera_background_path,
            current.camera_background_path
        );
        assert_eq!(
            submitted.camera_background_name,
            current.camera_background_name
        );
        assert!(submitted.camera_mirror);
        assert_eq!(submitted.microphone_gain, 125);
    }
}
