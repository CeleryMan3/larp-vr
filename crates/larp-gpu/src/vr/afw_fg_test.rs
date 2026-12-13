use super::*;
use crate::host::transition;
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

#[test]
#[ignore = "run alone with PDAFWPlugin.dll beside the test binary and LARP_DLSS_PATH set"]
fn combined_gpu_readback() {
    let dev = &crate::host::offline_host().unwrap().device;
    println!("{}", crate::dlss::prepare().unwrap());
    let full = std::env::var_os("LARP_TEST_FULL_SIZE").is_some();
    let far = std::env::var_os("LARP_TEST_FAR").is_some();
    let disparity = if far { 1 } else { 8 };
    let (w, h) = if far {
        (2688, 2496)
    } else if full {
        (3072u32, 2848u32)
    } else {
        (1920, 1080)
    };
    let mut post = crate::dlssfg::afw::Interpolator::default();
    let rt = D3D12_RESOURCE_STATE_RENDER_TARGET;
    let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    let copy = D3D12_RESOURCE_STATE_COPY_SOURCE;
    let tex = |format| {
        stereo::create_default_resource(
            dev,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: w as u64,
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                ..Default::default()
            },
            rt,
        )
        .unwrap()
    };
    let color = tex(DXGI_FORMAT_R10G10B10A2_UNORM);
    let depth = Arc::new(tex(DXGI_FORMAT_R32_FLOAT));
    let mv = Arc::new(tex(DXGI_FORMAT_R16G16_FLOAT));
    unsafe {
        let queue: ID3D12CommandQueue = dev
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        let fence: ID3D12Fence = dev.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let heap: ID3D12DescriptorHeap = dev
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 3,
                ..Default::default()
            })
            .unwrap();
        let mut rtvs = [heap.GetCPUDescriptorHandleForHeapStart(); 3];
        for (i, t) in [&color, &*depth, &*mv].into_iter().enumerate() {
            rtvs[i].ptr +=
                i * dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            dev.CreateRenderTargetView(t, None, rtvs[i]);
        }
        let mut pairs = 0;
        for seq in 1..=8 {
            let alloc: ID3D12CommandAllocator = dev
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list: ID3D12GraphicsCommandList = dev
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)
                .unwrap();
            let eye = seq as u32 % 2;
            let sign = if eye == 0 { 1 } else { -1 };
            let step = if std::env::var_os("LARP_TEST_STILL").is_some() {
                0
            } else {
                12
            };
            let shift = (seq as i32 - 1) * step;
            let edge = w as i32 / 2 + sign * disparity + shift;
            list.ClearRenderTargetView(rtvs[0], &[0.05, 0., 0., 1.], None);
            list.ClearRenderTargetView(
                rtvs[0],
                &[0.9, 0., 0., 1.],
                Some(&[windows::Win32::Foundation::RECT {
                    left: edge,
                    right: w as i32,
                    top: 0,
                    bottom: h as i32,
                }]),
            );
            list.ClearRenderTargetView(
                rtvs[1],
                &[if far { 0.00625 } else { 0.05 }, 0., 0., 0.],
                None,
            );
            list.ClearRenderTargetView(
                rtvs[2],
                &[
                    -2. * disparity as f32 * sign as f32 - step as f32,
                    0.,
                    0.,
                    0.,
                ],
                None,
            );
            list.ResourceBarrier(&[
                transition(&color, rt, read),
                transition(&depth, rt, read),
                transition(&mv, rt, read),
            ]);
            let d = DepthSnapshot {
                depth: Some(depth.clone()),
                motion: Some(mv.clone()),
                motion_scale: [1.; 2],
                jitter: [0.; 2],
                vectors_jittered: false,
                render: [w, h],
                near: 0.1,
                far: 1000.,
                fov_rad: 2.0 * (h as f32 * 0.06 / 64.0).atan(),
                depth_inverted: true,
                game_pitch_rad: None,
                cam_mtx: Some([
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 0.],
                    [-0.03 * sign as f32, 0., 0., 1.],
                ]),
                seq,
            };
            let c = StereoConstants {
                src_w: w,
                src_h: h,
                asw_stale_eye: 1 - eye,
                afw_baseline: 0.06,
                ..Default::default()
            };
            let _other = pd::record(dev, &queue, &list, &color, &d, &c).expect("PureDark pair");
            let frames = pd::interpolate(&mut post, &list, &d, &c);
            assert!(
                pd::interpolate(&mut post, &list, &d, &c).is_none(),
                "repeated frame"
            );
            let buffers = frames.as_ref().map(|eyes| {
                eyes.each_ref().map(|t| {
                    list.ResourceBarrier(&[transition(t, read, copy)]);
                    let b = crate::capture::read_back(dev, &list, t).unwrap();
                    list.ResourceBarrier(&[transition(t, copy, read)]);
                    b
                })
            });
            list.ResourceBarrier(&[
                transition(&color, read, rt),
                transition(&depth, read, rt),
                transition(&mv, read, rt),
            ]);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            queue.Signal(&fence, seq).unwrap();
            fence.SetEventOnCompletion(seq, Default::default()).unwrap();
            dev.GetDeviceRemovedReason().unwrap();
            if let Some(buffers) = buffers {
                pairs += 1;
                for (i, (buf, fp)) in buffers.into_iter().enumerate() {
                    let mut ptr = std::ptr::null_mut();
                    buf.Map(0, None, Some(&mut ptr)).unwrap();
                    let row = std::slice::from_raw_parts(
                        ptr.cast::<u8>()
                            .add(
                                fp.Offset as usize
                                    + fp.Footprint.RowPitch as usize * (h / 2) as usize,
                            )
                            .cast::<u32>(),
                        w as usize,
                    );
                    let pos = row
                        .iter()
                        .position(|v| v & 1023 > 470)
                        .unwrap_or(w as usize);
                    buf.Unmap(0, None);
                    println!("frame {seq} eye {i}: edge {pos}");
                    let expected = w as i32 / 2 + [disparity, -disparity][i] + shift - step / 2;
                    assert!(
                        pos.abs_diff(expected as usize) <= 2,
                        "expected edge at {expected}"
                    );
                }
            }
        }
        assert!(pairs >= 4, "generated {pairs} stereo pairs");
    }
}
