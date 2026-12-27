// Optional extension built into the pinned OpenMP LibRaw DLL. The stock
// entry points use the original CPU algorithm unless this thread opts in.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <libraw/libraw.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include <wrl/client.h>
#include <algorithm>
#include <cmath>
#include <atomic>
#include <chrono>
#include <mutex>
#include <vector>
#include "shader.h"

using Microsoft::WRL::ComPtr;

namespace {
void ck(HRESULT hr) {
    if (FAILED(hr))
        throw hr;
}
struct GPU {
    ComPtr<ID3D11Device> d;
    ComPtr<ID3D11DeviceContext> c;
    ComPtr<ID3D11ComputeShader> cs;
    ComPtr<ID3D11Buffer> lut, params;
    ComPtr<ID3D11ShaderResourceView> lv;
    struct Transform {
        int w, h;
        unsigned mask, pad;
        float m[3][4];
    };
    GPU() {
        ck(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                             D3D11_SDK_VERSION, &d, NULL, &c));
        ck(d->CreateComputeShader(shader, sizeof(shader), nullptr, &cs));
        D3D11_BUFFER_DESC bd{};
        bd.ByteWidth = sizeof(Transform);
        bd.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
        ck(d->CreateBuffer(&bd, nullptr, &params));
        bd.ByteWidth = 65536 * 4;
        bd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        bd.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_STRUCTURED;
        bd.StructureByteStride = 4;
        std::vector<float> table(65536);
        for (int i = 0; i < 65536; i++) {
            float f = i / 65535.0f;
            table[i] = f > 0.008856f ? powf(f, 1.f / 3.f) : 7.787f * f + 16.f / 116.f;
        }
        D3D11_SUBRESOURCE_DATA initial{table.data(), 0, 0};
        ck(d->CreateBuffer(&bd, &initial, &lut));
        ck(d->CreateShaderResourceView(lut.Get(), nullptr, &lv));
    }
    ComPtr<ID3D11ShaderResourceView> srv;
    ComPtr<ID3D11UnorderedAccessView> uav;
    ComPtr<ID3D11Buffer> a, b, stage;
    void trim() {
        srv.Reset();
        uav.Reset();
        a.Reset();
        b.Reset();
        stage.Reset();
        c->ClearState();
        c->Flush();
        ComPtr<IDXGIDevice3> dx;
        if (SUCCEEDED(d.As(&dx)))
            dx->Trim();
    }
    bool apply(libraw_data_t &p, const libraw_callbacks_t &callbacks) {
        const int rows = 512;
        int h = p.sizes.height;
        int w = p.sizes.width;
        D3D11_BUFFER_DESC bd{};
        // The extra rows are the two eight-row halos. One allocation
        // per photo avoids growing the buffers on the second band.
        bd.ByteWidth = w * std::min(h, rows + 16) * 8;
        bd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        bd.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_STRUCTURED;
        bd.StructureByteStride = 8;

        ck(d->CreateBuffer(&bd, nullptr, &a));
        bd.BindFlags = D3D11_BIND_UNORDERED_ACCESS;
        ck(d->CreateBuffer(&bd, nullptr, &b));
        bd.BindFlags = 0;
        bd.MiscFlags = 0;
        bd.StructureByteStride = 0;
        bd.Usage = D3D11_USAGE_STAGING;
        bd.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        ck(d->CreateBuffer(&bd, nullptr, &stage));

        ck(d->CreateShaderResourceView(a.Get(), nullptr, &srv));
        ck(d->CreateUnorderedAccessView(b.Get(), nullptr, &uav));
        for (int y = 0; y < h; y += rows) {
            if (callbacks.progress_cb &&
                callbacks.progress_cb(callbacks.progresscb_data, LIBRAW_PROGRESS_INTERPOLATE, y,
                                      h))
                return false;
            // Keep the CFA phase across bands. Overlapping rows only contribute
            // their original measured channel, preserved by the shader.
            int low = std::max(0, y - 8), high = std::min(h, y + rows + 8);
            band(p, low, high - low, y - low, std::min(rows, h - y));
        }
        return true;
    }
    void band(libraw_data_t &p, int first, int h, int skip, int rows) {
        int w = p.sizes.width;
        const double xyz[3][3] = {{0.4124564, 0.3575761, 0.1804375},
                                  {0.2126729, 0.7151522, 0.0721750},
                                  {0.0193339, 0.1191920, 0.9503041}};
        const float d65[3] = {0.95047f, 1.0f, 1.08883f};
        Transform m = {w, h, p.idata.filters, 0};
        for (int i = 0; i < 3; i++)
            for (int j = 0; j < 3; j++)
                for (int k = 0; k < 3; k++)
                    m.m[i][j] += float(xyz[i][k] * p.color.rgb_cam[k][j] / d65[i]);
        c->UpdateSubresource(params.Get(), 0, nullptr, &m, 0, 0);
        const UINT len = w * h * 8;
        D3D11_BOX region = {0, 0, 0, len, 1, 1};
        c->UpdateSubresource(a.Get(), 0, &region, p.image + w * first, 0, 0);
        ID3D11ShaderResourceView *views[2] = {srv.Get(), lv.Get()};
        c->CSSetShader(cs.Get(), nullptr, 0);
        c->CSSetShaderResources(0, 2, views);
        c->CSSetConstantBuffers(0, 1, params.GetAddressOf());
        c->CSSetUnorderedAccessViews(0, 1, uav.GetAddressOf(), nullptr);
        c->Dispatch((w + 15) / 16, (h + 15) / 16, 1);
        c->CopySubresourceRegion(stage.Get(), 0, 0, 0, 0, b.Get(), 0, &region);
        D3D11_MAPPED_SUBRESOURCE map{};
        ck(c->Map(stage.Get(), 0, D3D11_MAP_READ, 0, &map));
        memcpy(p.image + w * (first + skip), (char *)map.pData + w * skip * 8, w * rows * 8);
        c->Unmap(stage.Get(), 0);
        c->ClearState();
        ck(d->GetDeviceRemovedReason());
    }
};

enum class State { CPU, Requested, Complete, Failed };
thread_local State state = State::CPU;
std::timed_mutex compute;
std::atomic<bool> initializing{false};
bool disabled = false; // guarded by compute
GPU &device() {
    static GPU gpu;
    return gpu;
}

bool bayer(const libraw_data_t &p) {
    auto f = p.idata.filters;
    // LibRaw has collapsed both greens by this stage. Require a repeating
    // RGGB, GRBG, GBRG or BGGR pattern, three channels and a usable interior.
    return p.idata.colors == 3 && p.sizes.width >= 16 && p.sizes.height >= 16 &&
           (f == 0x94949494u || f == 0x61616161u || f == 0x49494949u || f == 0x16161616u);
}
} // namespace

// Called from the pinned LibRaw AHD entry point after border interpolation.
// A busy device leaves the whole operation on the original CPU path.
bool ultrapxl_ahd(libraw_data_t &image, const libraw_callbacks_t &callbacks) {
    if (state != State::Requested || !bayer(image))
        return false;
    // Large sensors can reach AHD just before asynchronous setup finishes.
    // Bound this one-time wait and never queue behind another image.
    std::unique_lock lock(compute, std::defer_lock);
    if (initializing.load() && size_t(image.sizes.width) * image.sizes.height >= 8000000)
        lock.try_lock_for(std::chrono::milliseconds(50));
    else
        lock.try_lock();
    if (!lock || disabled)
        return false;
    GPU *gpu = nullptr;
    try {
        gpu = &device();
        const bool complete = gpu->apply(image, callbacks);
        gpu->trim();
        if (complete) {
            state = State::Complete;
            return true;
        }
    } catch (...) {
        disabled = true;
        if (!gpu)
            return false; // setup failed before touching the image
        gpu->trim();
        state = State::Failed;
    }
    // Cancel LibRaw processing. No later stage can see a partially written
    // band. The caller may retry a device error in a fresh CPU context.
    throw LIBRAW_EXCEPTION_CANCELLED_BY_CALLBACK;
}

extern "C" __declspec(dllexport) void ultrapxl_gpu_warm_v1() noexcept {
    std::lock_guard lock(compute);
    initializing.store(true);
    try {
        if (!disabled)
            (void)device();
    } catch (...) {
        disabled = true;
    }
    initializing.store(false);
}

// 0 = CPU, 1 = GPU, 2 = discard and reopen on CPU, -1 = decoder error/cancel.
extern "C" __declspec(dllexport) int ultrapxl_gpu_process_v1(libraw_data_t *data) noexcept {
    state = State::Requested;
    int result = -1;
    try {
        result = libraw_dcraw_process(data);
    } catch (...) {
        // Keep decoder exceptions inside the DLL boundary.
        result = -1;
    }
    const auto done = state;
    state = State::CPU;
    if (done == State::Failed)
        return 2;
    if (result != 0)
        return -1;
    return done == State::Complete ? 1 : 0;
}
