use std::env;
use std::fs;
use std::path::PathBuf;

fn transpile_wgsl(name: &str, wgsl_src: &str, out_dir: &PathBuf) {
    let module = naga::front::wgsl::parse_str(wgsl_src)
        .unwrap_or_else(|e| panic!("WGSL parse failed for {name}: {}", e.emit_to_string(wgsl_src)));

    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("WGSL validation failed for {name}: {e:?}"));

    // 1. Emit Windows D3D11 HLSL (Shader Model 5.0)
    let hlsl_opts = naga::back::hlsl::Options {
        shader_model: naga::back::hlsl::ShaderModel::V5_0,
        ..Default::default()
    };
    let mut hlsl_code = String::new();
    let mut hlsl_writer = naga::back::hlsl::Writer::new(&mut hlsl_code, &hlsl_opts);
    hlsl_writer
        .write(&module, &info, None)
        .unwrap_or_else(|e| panic!("HLSL codegen failed for {name}: {e:?}"));
    fs::write(out_dir.join(format!("{name}.hlsl")), hlsl_code).unwrap();

    // 2. Emit macOS Apple Silicon Metal Shading Language (MSL 2.4)
    let msl_opts = naga::back::msl::Options {
        lang_version: (2, 4),
        ..Default::default()
    };
    let msl_pipe_opts = naga::back::msl::PipelineOptions::default();
    let (msl_code, _) = naga::back::msl::write_string(&module, &info, &msl_opts, &msl_pipe_opts)
        .unwrap_or_else(|e| panic!("MSL codegen failed for {name}: {e:?}"));
    fs::write(out_dir.join(format!("{name}.msl")), msl_code).unwrap();
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let shader_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("shaders");

    for name in ["image_display", "pano_project", "raw_demosaic_rcd", "mipmap_lanczos"] {
        let path = shader_dir.join(format!("{name}.wgsl"));
        println!("cargo:rerun-if-changed={}", path.display());
        let src = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Failed to read {}: {e}", path.display()));
        transpile_wgsl(name, &src, &out_dir);
    }
}
