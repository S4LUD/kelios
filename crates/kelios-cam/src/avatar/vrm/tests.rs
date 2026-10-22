use super::Model;
use serde_json::{Value, json};
fn fixture() -> (Value, Vec<u8>) {
    let mut data = Vec::new();
    for values in [
        [-0.1f32, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.2, 0.0],
        [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        [0.0, 0.01, 0.0, 0.0, 0.01, 0.0, 0.0, 0.01, 0.0],
    ] {
        for value in values {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    let bind = json!({"morphTargetBinds":[{"node":0,"index":0,"weight":1.0}]});
    (
        json!({"asset":{"version":"2.0"},"extensionsUsed":["VRMC_vrm"],"extensions":{"VRMC_vrm":{"specVersion":"1.0","meta":{"name":"Test avatar","authors":["Kelios test"]},"humanoid":{"humanBones":{"head":{"node":0}}},"expressions":{"preset":{"blink":bind,"aa":bind}}}},"buffers":[{"byteLength":108}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-0.1,0.0,0.0],"max":[0.1,0.2,0.0]},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC3"}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"targets":[{"POSITION":2}]}]}],"scenes":[{"nodes":[0]}],"scene":0}),
        data,
    )
}
fn glb(json: &Value, bin: &[u8]) -> Vec<u8> {
    let mut text = serde_json::to_vec(json).unwrap();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&((28 + text.len() + bin.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4e4f534au32.to_le_bytes());
    out.extend(text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004e4942u32.to_le_bytes());
    out.extend(bin);
    out
}
#[test]
fn embedded_vrm_profile_maps_expressions_and_preserves_metadata() {
    let (json, data) = fixture();
    let model = Model::load(&glb(&json, &data)).unwrap();
    assert_eq!(model.name, "Test avatar");
    assert_eq!(model.authors, "Kelios test");
    assert_eq!(model.primitives.len(), 1);
    assert_eq!(
        model.primitives[0].vertices[0].blink_left,
        [0.0, 0.005, 0.0]
    );
    assert_eq!(model.primitives[0].vertices[0].mouth, [0.0, 0.01, 0.0]);
}
#[test]
fn malformed_and_unsupported_models_fail_without_panicking() {
    let (original, data) = fixture();
    for mutate in 0..11 {
        let mut json = original.clone();
        match mutate {
            0 => json["extensions"]["VRMC_vrm"]["specVersion"] = json!("0.0"),
            1 => json["buffers"][0]["uri"] = json!("https://invalid.example/model.bin"),
            2 => json["nodes"][0]["children"] = json!([0]),
            3 => json["accessors"][0]["count"] = json!(900001),
            4 => json["accessors"][0]["count"] = json!(0),
            5 => json["bufferViews"][0]["byteOffset"] = json!(99999999),
            6 => json["extensions"]["VRMC_vrm"]["expressions"]["preset"]["aa"] = Value::Null,
            7 => {
                json["extensions"]["VRMC_vrm"]["expressions"]["preset"]["aa"]["morphTargetBinds"]
                    [0]["index"] = json!(200)
            }
            8 => json["accessors"][1]["type"] = json!("VEC2"),
            9 => json["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]),
            _ => json["nodes"][0]["scale"] = json!([0, 0, 0]),
        };
        assert!(
            Model::load(&glb(&json, &data)).is_err(),
            "Accepted invalid model case {mutate}"
        );
    }
    for n in 0..20 {
        assert!(Model::load(&vec![0; n]).is_err());
    }
    let mut invalid = data.clone();
    invalid[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Model::load(&glb(&original, &invalid)).is_err());
}
