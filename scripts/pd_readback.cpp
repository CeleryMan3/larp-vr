// Run in an x64 Visual Studio developer prompt from the repository root.
// cl /std:c++17 /EHsc /MD scripts\pd_readback.cpp d3d12.lib
// Place the pinned DLL beside pd_readback.exe. Use --missing to test rejection
// in a folder without the DLL. No game, runtime or headset is required.
// Check a 10-bit color plane with half-resolution depth and motion, including
// repeated headset frames and a skipped game frame. Fail on D3D12 errors.
#include "../crates/larp-gpu/src/vr/pd.cpp"
#include <cstdio>
#include <DirectXPackedVector.h>
#define OK(x)                                                                                                          \
    if (FAILED(x))                                                                                                     \
    {                                                                                                                  \
        printf("failed %d\n", __LINE__);                                                                               \
        return 1;                                                                                                      \
    }
int main(int argc, char **argv)
{
    // --near / --far exercise non-float inputs at a real headset aspect ratio.
    const bool badFlow = argc == 2 && !strcmp(argv[1], "--bad-flow");
    const bool moving = badFlow || argc == 2 && !strcmp(argv[1], "--moving");
    const bool d32 = argc == 2 && !strcmp(argv[1], "--d32s8");
    const bool padded = argc == 2 && !strcmp(argv[1], "--d24");
    const bool close = d32 || padded || (argc == 2 && !strcmp(argv[1], "--near"));
    const bool converted = close || (argc == 2 && !strcmp(argv[1], "--far"));
    const UINT w = converted ? 3072 : 640, h = converted ? 2848 : 384;
    const UINT rw = converted ? 2048 : 320, rh = converted ? 1904 : 192;
    const float fov = converted ? XM_PIDIV2 : 1.3f;
    const float ipd = converted ? .0598f : .064f;
    const float distance = moving ? .5f : close ? .5f : converted ? 5.f : 2.f;
    const float disparity = ipd * h / (2 * distance * tanf(.5f * fov));
    ID3D12Debug *debug;
    if (SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug))))
    {
        debug->EnableDebugLayer();
        puts("debug layer active");
    }
    ID3D12Device *dev;
    OK(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_12_0, IID_PPV_ARGS(&dev)));
    ID3D12CommandQueue *q;
    D3D12_COMMAND_QUEUE_DESC qd{};
    OK(dev->CreateCommandQueue(&qd, IID_PPV_ARGS(&q)));
    ID3D12CommandAllocator *a;
    OK(dev->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&a)));
    List *l;
    OK(dev->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, a, nullptr, IID_PPV_ARGS(&l)));
    ID3D12Fence *f;
    OK(dev->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&f)));
    auto evt = CreateEvent(nullptr, 0, 0, nullptr);
    Resource *r[3];
    DXGI_FORMAT formats[] = {DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT};
    if (converted)
    {
        formats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        formats[1] = DXGI_FORMAT_R16_UNORM;
        formats[2] = d32 ? DXGI_FORMAT_R16G16_FLOAT : DXGI_FORMAT_R16G16_SNORM;
    }
    D3D12_HEAP_PROPERTIES heap = {D3D12_HEAP_TYPE_DEFAULT};
    D3D12_DESCRIPTOR_HEAP_DESC hd = {D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 3};
    ID3D12DescriptorHeap *rt;
    OK(dev->CreateDescriptorHeap(&hd, IID_PPV_ARGS(&rt)));
    auto handle = rt->GetCPUDescriptorHandleForHeapStart();
    for (int i = 0; i < 3; i++)
    {
        D3D12_RESOURCE_DESC d = {D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                                 0,
                                 i ? rw : w,
                                 i ? rh : h,
                                 1,
                                 1,
                                 formats[i],
                                 {1, 0},
                                 D3D12_TEXTURE_LAYOUT_UNKNOWN,
                                 D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET};
        if ((padded || d32) && i == 1)
        {
            d.Format = d32 ? DXGI_FORMAT_R32G8X24_TYPELESS : DXGI_FORMAT_R24G8_TYPELESS;
            d.Height = padded ? rh + 144 : rh;
            d.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
            OK(dev->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &d, D3D12_RESOURCE_STATE_DEPTH_WRITE, nullptr,
                                            IID_PPV_ARGS(&r[i])));
            D3D12_DESCRIPTOR_HEAP_DESC dd = {D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 1};
            ID3D12DescriptorHeap *ds;
            OK(dev->CreateDescriptorHeap(&dd, IID_PPV_ARGS(&ds)));
            D3D12_DEPTH_STENCIL_VIEW_DESC view{};
            view.Format = d32 ? DXGI_FORMAT_D32_FLOAT_S8X24_UINT : DXGI_FORMAT_D24_UNORM_S8_UINT;
            view.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2D;
            auto cpu = ds->GetCPUDescriptorHandleForHeapStart();
            dev->CreateDepthStencilView(r[i], &view, cpu);
            l->ClearDepthStencilView(cpu, D3D12_CLEAR_FLAG_DEPTH, .1f / distance, 0, 0, nullptr);
            D3D12_RESOURCE_BARRIER barrier{};
            barrier.Transition = {r[i], D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, D3D12_RESOURCE_STATE_DEPTH_WRITE,
                                  inputState};
            l->ResourceBarrier(1, &barrier);
            continue;
        }
        OK(dev->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &d, D3D12_RESOURCE_STATE_RENDER_TARGET, nullptr,
                                        IID_PPV_ARGS(&r[i])));
        dev->CreateRenderTargetView(r[i], nullptr, handle);
        float value[] = {i == 0 ? 0.75f : i == 1 ? .1f / distance : 0.f, 0, 0, 1};
        l->ClearRenderTargetView(handle, value, 0, nullptr);
        if (i == 0)
        {
            D3D12_RECT rect{0, 0, LONG(w / 2), LONG(h)};
            float black[] = {0, 0, 0, 1};
            l->ClearRenderTargetView(handle, black, 1, &rect);
        }
        D3D12_RESOURCE_BARRIER b{};
        b.Transition = {r[i], 0, D3D12_RESOURCE_STATE_RENDER_TARGET, inputState};
        l->ResourceBarrier(1, &b);
        handle.ptr += dev->GetDescriptorHandleIncrementSize(hd.Type);
    }
    Resource *read;
    heap.Type = D3D12_HEAP_TYPE_READBACK;
    D3D12_RESOURCE_DESC rd = {D3D12_RESOURCE_DIMENSION_BUFFER, 0, w * h * 4 + 512, 1, 1, 1, DXGI_FORMAT_UNKNOWN, {1, 0},
                              D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    OK(dev->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &rd, D3D12_RESOURCE_STATE_COPY_DEST, nullptr,
                                    IID_PPV_ARGS(&read)));
    for (int i = 0; i < 5; i++)
    {
        // Move a foreground strip across a far plane, with a reversal. Supply
        // current-to-previous raw cross-eye motion in render pixels.
        const int centers[] = {190, 226, 262, 245, 219};
        const int sign = (i % 2) ? 1 : -1;
        const int start = centers[i] - sign * 16;
        if (moving)
        {
            auto rtHandle = rt->GetCPUDescriptorHandleForHeapStart();
            for (int a = 0; a < 3; a++)
            {
                D3D12_RESOURCE_BARRIER transition{};
                transition.Transition = {r[a], 0, inputState, D3D12_RESOURCE_STATE_RENDER_TARGET};
                l->ResourceBarrier(1, &transition);
                float background[] = {a == 0 ? .20f : a == 1 ? .025f : sign * 2.f, 0, 0, 1};
                float surface[] = {a == 0   ? .75f
                                   : a == 1 ? .2f
                                            : (sign * 32.f + (i ? centers[i - 1] - centers[i] : 0)) * .5f,
                                   0, 0, 1};
                if (badFlow && a == 2) surface[0] = 0; // Missing object vectors.
                const int divisor = a == 0 ? 1 : 2;
                D3D12_RECT region = {start / divisor, 0, (start + 96) / divisor, LONG(h / divisor)};
                l->ClearRenderTargetView(rtHandle, background, 0, nullptr);
                l->ClearRenderTargetView(rtHandle, surface, 1, &region);
                std::swap(transition.Transition.StateBefore, transition.Transition.StateAfter);
                l->ResourceBarrier(1, &transition);
                rtHandle.ptr += dev->GetDescriptorHandleIncrementSize(hd.Type);
            }
        }
        float world[] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, (i % 2 ? .5f : -.5f) * ipd, 0, 0, 1};
        Resource *out = nullptr;
        int status = larp_pd_warp(dev, q, l, r[0], r[1], r[2], rw, rh, world, fov, .1f, 1000, ipd, 1, 1, i % 2,
                                  i == 4 ? 9 : i + 1, &out);
        printf("status %d result %p state %d\n", status, out, s.inputs[0].color.state);
        fflush(stdout);
        if (argc == 2 && !strcmp(argv[1], "--missing"))
            return status == -1 && !out ? 0 : 7;
        if (!out || status != ((i == 0 || i == 4) ? 1 : 3))
            return 2;
        Resource *cached = nullptr;
        if (larp_pd_warp(dev, q, l, r[0], r[1], r[2], rw, rh, world, fov, .1f, 1000, ipd, 1, 1, i % 2,
                         i == 4 ? 9 : i + 1, &cached) != 2 ||
            cached != out)
            return 4;
        D3D12_RESOURCE_BARRIER b{};
        b.Transition = {out, 0, readState, D3D12_RESOURCE_STATE_COPY_SOURCE};
        l->ResourceBarrier(1, &b);
        D3D12_TEXTURE_COPY_LOCATION from{out}, to{read, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
        to.PlacedFootprint = {0, {formats[0], w, h, 1, w * 4}};
        l->CopyTextureRegion(&to, 0, 0, 0, &from, nullptr);
        std::swap(b.Transition.StateBefore, b.Transition.StateAfter);
        l->ResourceBarrier(1, &b);
        if (moving)
        {
            // Read one R16G16_FLOAT vector from the prepared foreground.
            auto mv = s.inputs[i % 2].motion.tex;
            b.Transition = {mv, 0, readState, D3D12_RESOURCE_STATE_COPY_SOURCE};
            l->ResourceBarrier(1, &b);
            D3D12_TEXTURE_COPY_LOCATION source{mv};
            to.PlacedFootprint = {UINT64(w) * h * 4, {DXGI_FORMAT_R16G16_FLOAT, 1, 1, 1, 256}};
            UINT x = UINT(start + 48);
            D3D12_BOX box{x, h / 2, 0, x + 1, h / 2 + 1, 1};
            l->CopyTextureRegion(&to, 0, 0, 0, &source, &box);
            std::swap(b.Transition.StateBefore, b.Transition.StateAfter);
            l->ResourceBarrier(1, &b);
        }
        OK(l->Close());
        ID3D12CommandList *lists[] = {l};
        q->ExecuteCommandLists(1, lists);
        OK(q->Signal(f, i + 1));
        OK(f->SetEventOnCompletion(i + 1, evt));
        if (WaitForSingleObject(evt, 5000) != 0 || FAILED(dev->GetDeviceRemovedReason()))
            return 3;
        unsigned *p;
        OK(read->Map(0, nullptr, (void **)&p));
        const int maxRed = converted ? 255 : 1023;
        if (moving)
        {
            const int expectedStart = centers[i] + sign * 16;
            const float mvX = DirectX::PackedVector::XMConvertHalfToFloat(WORD(p[w * h]));
            const float expectedX = badFlow ? 0.f : float(sign * 32 + (i ? centers[i - 1] - centers[i] : 0));
            printf("flow x %.2f expected %.2f\n", mvX, expectedX);
            if (!(fabsf(mvX - expectedX) < .01f) || (p[w * h] & 0x7fff0000))
                return 11;
            int ghosts = 0, missing = 0, holes = 0;
            for (int x = 80; x < 500; ++x)
            {
                if ((p[w * (h / 2) + x] & 1023) < 120)
                    ++holes;
                const bool red = (p[w * (h / 2) + x] & 1023) > 380;
                if (red && (x < expectedStart - 2 || x >= expectedStart + 98))
                    ++ghosts;
                if (!red && x >= expectedStart + 2 && x < expectedStart + 94)
                    ++missing;
            }
            printf("moving: ghosts=%d missing=%d holes=%d\n", ghosts, missing, holes);
            if (ghosts || missing || holes)
                return 10;
        }
        else
        {
            const int mid = int(w / 2);
            int edge = mid - int(disparity) - 32;
            while (edge < mid + disparity + 32 && (p[w * (h / 2) + edge] & maxRed) < unsigned(maxRed * .375f))
                ++edge;
            const float expected = mid + (i % 2 ? disparity : -disparity);
            printf("edge %d expected %.1f at %.2f m\n", edge, expected, distance);
            if (fabsf(edge - expected) > 1.5f)
                return 8;
            if (fabsf(float(p[w * (h / 2) + w * 3 / 4] & maxRed) - maxRed * .75f) > 2)
                return 5;
        }
        read->Unmap(0, nullptr);
        ID3D12InfoQueue *iq = nullptr;
        if (SUCCEEDED(dev->QueryInterface(IID_PPV_ARGS(&iq))))
        {
            for (UINT64 j = 0; j < iq->GetNumStoredMessages(); j++)
            {
                SIZE_T n = 0;
                iq->GetMessage(j, nullptr, &n);
                std::vector<BYTE> msg(n);
                auto p = (D3D12_MESSAGE *)msg.data();
                iq->GetMessage(j, p, &n);
                if (p->Severity <= D3D12_MESSAGE_SEVERITY_ERROR)
                {
                    puts(p->pDescription);
                    return 6;
                }
            }
            iq->ClearStoredMessages();
            iq->Release();
        }
        OK(a->Reset());
        OK(l->Reset(a, nullptr));
    }
}
