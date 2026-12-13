// Run from the repository root in an x64 Visual Studio developer prompt.
// cl /EHsc scripts\afw_readback.cpp d3d11.lib d3dcompiler.lib && afw_readback.exe
//
// Read back the production HLSL gather function using Direct3D 11, without
// a game or headset. Each row has a different motion vector. A 1 m plane
// projects a 4 px baseline. The first four rows check static cancellation
// and +/-3 px movement. The rest check zero, excessive and invalid flow,
// then depth disagreement. Those pixels must come from the fresh eye.
#include <cmath>
#include <cstdio>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <fstream>
#include <string>
#define OK(x)                                                                                                          \
    if (FAILED(x))                                                                                                     \
    {                                                                                                                  \
        printf("failed on line %d\n", __LINE__);                                                                       \
        return 1;                                                                                                      \
    }
int main()
{
    std::ifstream f("crates/larp-gpu/src/vr/vrstereo.hlsl");
    if (!f)
    {
        puts("Run from the repository root.");
        return 1;
    }
    std::string s((std::istreambuf_iterator<char>(f)), {});
    s += R"(
 [numthreads(1,1,1)]
 void Test(uint3 id:SV_DispatchThreadID){
   int eye = id.x & 1;
   float2 q=float2(50.5,id.x+0.5);
   int srcEye=eye;
   afw_gather(eye,q,srcEye);
   // A thin stripe at x=65 crosses a depth discontinuity at x=60.
   // Count the number of times a lateral move draws it.
   uint hits = 0;
   for(int x=0;x<100;x++) {
       float2 p=float2(x+.5,0.5);
       hits += int(translated_sample(eye,p,p).x)==65 ? 1 : 0;
   }
   eye_l[id.xy]=float4(q,srcEye,hits);
 })";
    ID3DBlob *bc = nullptr, *err = nullptr;
    HRESULT hr = D3DCompile(s.data(), s.size(), nullptr, nullptr, nullptr, "Test", "cs_5_0", 0, 0, &bc, &err);
    if (FAILED(hr))
    {
        puts((char *)err->GetBufferPointer());
        return 1;
    }
    ID3D11Device *d;
    ID3D11DeviceContext *c;
    OK(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0, D3D11_SDK_VERSION, &d, nullptr,
                         &c));
    ID3D11ComputeShader *cs;
    OK(d->CreateComputeShader(bc->GetBufferPointer(), bc->GetBufferSize(), nullptr, &cs));
    c->CSSetShader(cs, nullptr, 0);
    float pc[64] = {};
    auto u = (unsigned *)pc;
    u[0] = u[2] = 100;
    u[1] = u[3] = 8;
    pc[6] = pc[7] = pc[11] = pc[39] = pc[55] = 1;
    pc[8] = 0.1f;
    pc[38] = 100;
    u[36] = 8 | (1u << 8) | (1u << 12);
    pc[12] = 1;
    pc[40] = pc[44] = .2f;
    u[43] = 2;
    pc[62] = 0.08f;
    D3D11_BUFFER_DESC bd = {sizeof(pc), D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER};
    D3D11_SUBRESOURCE_DATA sd = {pc};
    ID3D11Buffer *cb;
    OK(d->CreateBuffer(&bd, &sd, &cb));
    c->CSSetConstantBuffers(0, 1, &cb);
    float flow[8] = {4, -4, 7, -7, 0, 50, NAN, -6};
    for (int slot : {1, 5, 6})
    {
        float data[800][4] = {};
        for (int i = 0; i < 800; ++i)
            data[i][0] = slot == 5 ? flow[i / 100] : slot == 6 && i >= 700 ? 0.5f : (slot == 1 && i < 60 ? .1f : slot == 1 && i < 100 ? .01f : .1f);
        D3D11_TEXTURE2D_DESC td = {
            100, 8, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE};
        sd = {data, 1600};
        ID3D11Texture2D *t;
        OK(d->CreateTexture2D(&td, &sd, &t));
        ID3D11ShaderResourceView *v;
        OK(d->CreateShaderResourceView(t, nullptr, &v));
        c->CSSetShaderResources(slot, 1, &v);
    }
    D3D11_TEXTURE2D_DESC td = {
        8, 1, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS};
    ID3D11Texture2D *out, *read;
    OK(d->CreateTexture2D(&td, nullptr, &out));
    ID3D11UnorderedAccessView *v;
    OK(d->CreateUnorderedAccessView(out, nullptr, &v));
    c->CSSetUnorderedAccessViews(2, 1, &v, nullptr);
    c->Dispatch(8, 1, 1);
    td.Usage = D3D11_USAGE_STAGING;
    td.BindFlags = 0;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    OK(d->CreateTexture2D(&td, nullptr, &read));
    c->CopyResource(read, out);
    D3D11_MAPPED_SUBRESOURCE map;
    OK(c->Map(read, 0, D3D11_MAP_READ, 0, &map));
    float expect[] = {50.5, 50.5, 53.5, 47.5, 46.5, 54.5, 46.5, 54.5};
    for (int i = 0; i < 8; i++)
    {
        float *p = (float *)map.pData + i * 4;
        printf("case %d: x=%.2f eye=%.0f\n", i, p[0], p[2]);
        printf("stripe copies %.0f\n",p[3]);
        if (p[3] != 1) return 3;
        if (!(fabs(p[0] - expect[i]) < 0.001) || p[2] != ((i & 1) ^ (i >= 4)))
            return 2;
    }
    puts("passed");
}
