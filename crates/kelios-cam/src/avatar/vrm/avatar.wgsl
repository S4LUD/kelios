struct Uniform { view: mat4x4<f32>, expression: vec4<f32>, color:vec4<f32>, options:vec4<f32> }
@group(0) @binding(0) var<uniform> u:Uniform;
@group(0) @binding(1) var<storage,read> bones:array<mat4x4<f32>>;
@group(0) @binding(2) var image:texture_2d<f32>;
@group(0) @binding(3) var image_sampler:sampler;
struct Input {
    @location(0) position:vec3<f32>, @location(1) normal:vec3<f32>, @location(2) uv:vec2<f32>,
    @location(3) joints:vec4<u32>, @location(4) weights:vec4<f32>,
    @location(5) blink_left:vec3<f32>, @location(6) blink_right:vec3<f32>, @location(7) mouth:vec3<f32>,
}
struct Output { @builtin(position) position:vec4<f32>, @location(0) uv:vec2<f32>, @location(1) normal:vec3<f32> }
@vertex fn vs(v:Input)->Output {
    let transform=bones[v.joints.x]*v.weights.x+bones[v.joints.y]*v.weights.y+bones[v.joints.z]*v.weights.z+bones[v.joints.w]*v.weights.w;
    let pos=v.position+v.blink_left*u.expression.x+v.blink_right*u.expression.y+v.mouth*u.expression.z;
    var out:Output;out.position=u.view*transform*vec4<f32>(pos,1.0);out.uv=v.uv;out.normal=(transform*vec4<f32>(v.normal,0.0)).xyz;return out;
}
@fragment fn fs(v:Output)->@location(0) vec4<f32> {
    let color=textureSample(image,image_sampler,v.uv)*u.color;
    if color.a<u.options.x { discard; }
    // Soft fixed lighting avoids flattening the face; advanced MToon effects
    // (outlines, matcap and rim lighting) are intentionally not emulated.
    let light=0.82+0.18*max(dot(normalize(v.normal),normalize(vec3<f32>(-0.3,0.6,1.0))),0.0);
    return vec4<f32>(color.rgb*light,select(1.0,color.a,u.options.y>0.5));
}
