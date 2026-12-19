// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The graphics instance eframe is given on Windows: its backends and its DirectX 12 presentation;
//! and the device limits asked for on every platform.

use super::*;

fn configured_backends(backends: Backends) -> Backends {
    let mut options = NativeOptions::default();
    configure_backends(&mut options, backends);
    let WgpuSetup::CreateNew(create) = options.wgpu_options.wgpu_setup else {
        panic!("default native options must create a wgpu instance");
    };
    create.instance_descriptor.backends
}

const fn adapter(device_type: DeviceType, meets_limits: bool) -> Dx12Adapter {
    Dx12Adapter { device_type, meets_limits }
}

#[test]
fn windows_default_initializes_only_dx12() {
    // eframe's own default (PRIMARY | GL) would initialize OpenGL as well.
    let WgpuSetup::CreateNew(eframe_default) = NativeOptions::default().wgpu_options.wgpu_setup else {
        panic!("default native options must create a wgpu instance");
    };
    assert!(eframe_default.instance_descriptor.backends.contains(Backends::GL));
    let gpu = [adapter(DeviceType::IntegratedGpu, true)];
    assert_eq!(configured_backends(choose_backends(None, &gpu)), Backends::DX12);
}

#[test]
fn gl_when_dx12_has_no_usable_gpu() {
    // #316: no DirectX 12 driver, so DirectX 12 offers only WARP (or nothing) and lags.
    let warp_only = [adapter(DeviceType::Cpu, true)];
    assert_eq!(choose_backends(None, &warp_only), Backends::GL | Backends::DX12);
    assert_eq!(choose_backends(None, &[]), Backends::GL);
    // A GPU that can't create eframe's device: GL alone, so it isn't picked over the GL one.
    let weak_gpu = [adapter(DeviceType::IntegratedGpu, false), adapter(DeviceType::Cpu, true)];
    assert_eq!(choose_backends(None, &weak_gpu), Backends::GL);
    // Any usable GPU keeps DirectX 12 only, next to WARP or a weaker GPU.
    let mixed = [adapter(DeviceType::Cpu, true), adapter(DeviceType::IntegratedGpu, false), adapter(DeviceType::DiscreteGpu, true)];
    assert_eq!(choose_backends(None, &mixed), Backends::DX12);
}

#[test]
fn the_clear_colour_is_opaque() {
    // With premultiplied alpha a see-through clear colour would show what is behind the window
    // wherever nothing is drawn.
    assert_eq!(crate::CLEAR_COLOR.a(), 255);
    assert_eq!(crate::CLEAR_COLOR.to_normalized_gamma_f32()[3], 1.0);
}

/// What the GPU allocator holds for a window's worth of drawing (a font atlas uploaded, a
/// vertex buffer written) with each hint, measured on this machine's DirectX 12 adapter: the
/// small blocks must hold less. Skipped where there is none.
#[cfg(target_os = "windows")]
#[test]
fn small_gpu_blocks_hold_less_memory() {
    use eframe::wgpu;
    if !wgpu::Instance::enabled_backend_features().contains(Backends::DX12) {
        return;
    }
    let reserved = |hint: MemoryHints| -> Option<u64> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor { backends: Backends::DX12, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let adapter = crate::block_on::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, queue) =
            crate::block_on::block_on(adapter.request_device(&DeviceDescriptor { memory_hints: hint, ..Default::default() })).ok()?;
        let size = wgpu::Extent3d { width: 2048, height: 2048, depth_or_array_layers: 1 };
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let texels = vec![0x80u8; 2048 * 2048 * 4];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &atlas, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &texels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2048 * 4), rows_per_image: Some(2048) },
            size,
        );
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vertices"),
            size: 1 << 20,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&vertices, 0, &vec![0u8; 1 << 20]);
        queue.submit(std::iter::empty::<wgpu::CommandBuffer>());
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let report = device.generate_allocator_report()?;
        Some(report.total_reserved_bytes)
    };
    let (Some(performance), Some(small)) = (reserved(MemoryHints::Performance), reserved(MemoryHints::MemoryUsage)) else {
        return;
    };
    println!("GPU allocator reserved: Performance {} MiB, MemoryUsage {} MiB", performance >> 20, small >> 20);
    assert!(small < performance, "MemoryUsage {small} bytes, Performance {performance} bytes");
}

#[test]
fn the_gpu_allocator_uses_small_blocks() {
    let descriptor = with_small_gpu_blocks(DeviceDescriptor { label: Some("egui wgpu device"), ..Default::default() });
    assert!(matches!(descriptor.memory_hints, MemoryHints::MemoryUsage));
    assert_eq!(descriptor.label, Some("egui wgpu device"));
}

#[test]
fn a_5k_window_can_be_a_surface_on_a_chip_that_offers_large_textures() {
    // A 5120-wide display at 2× scaling asks for a 10240-pixel surface, which aborted the app
    // when the device had been created with eframe's 8192 (#2716).
    let adapter = Limits { max_texture_dimension_2d: 32_768, ..Limits::default() };
    let fitted = fit_limits(&eframe_wanted(), &adapter);
    assert_eq!(fitted.max_texture_dimension_2d, 32_768);
    assert!(10_240 <= fitted.max_texture_dimension_2d);
    // A chip that offers less than the surface needs keeps what it offers and is refused no
    // earlier than it was before: never more than the adapter allows.
    let small = Limits { max_texture_dimension_2d: 4_096, ..Limits::default() };
    assert_eq!(fit_limits(&eframe_wanted(), &small).max_texture_dimension_2d, 4_096);
}
