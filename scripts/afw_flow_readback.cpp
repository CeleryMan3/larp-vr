// From an x64 developer prompt at the repository root:
// cl /EHsc scripts\afw_flow_readback.cpp d3d11.lib d3dcompiler.lib
// Execute the actual DLSS-SR velocity pass. D3D11 needs no embedded D3D12 root signature.
#include <cmath>
#include <cstdio>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <fstream>
#include <string>
#define OK(x) if (FAILED(x)) { printf("failed at line %d\n",__LINE__); return 1; }
int main() {
    std::ifstream f("crates/larp-gpu/src/dlss.rs");
    std::string s((std::istreambuf_iterator<char>(f)), {});
    auto start = s.find("cbuffer PC", s.find("mod stereo_mvec {"));
    s = s.substr(start, s.find("[RootSignature(RS)]", s.find("void CS_FixLeft", start)) - start);
    s.erase(s.find("[RootSignature(RS)]"), std::string("[RootSignature(RS)]").size());
    ID3DBlob *bc=nullptr, *err=nullptr;
    if (FAILED(D3DCompile(s.data(),s.size(),nullptr,nullptr,nullptr,"CS_FixLeft","cs_5_0",0,0,&bc,&err))) {
        if (err) puts((char*)err->GetBufferPointer());
        return 1;
    }
    ID3D11Device *d;
    ID3D11DeviceContext *c;
    OK(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,0,nullptr,0,D3D11_SDK_VERSION,&d,nullptr,&c));
    ID3D11ComputeShader *cs;
    OK(d->CreateComputeShader(bc->GetBufferPointer(),bc->GetBufferSize(),nullptr,&cs));
    c->CSSetShader(cs,nullptr,0);
    float pc[44]={};
    for(int i=0;i<16;i+=5) pc[i]=pc[16+i]=1;
    auto u=(unsigned*)pc;
    u[32]=u[33]=8;
    pc[34]=pc[35]=1;
    u[36]=u[37]=u[38]=1;
    pc[40]=.75f;
    D3D11_BUFFER_DESC bd={sizeof(pc),D3D11_USAGE_DEFAULT,D3D11_BIND_CONSTANT_BUFFER};
    D3D11_SUBRESOURCE_DATA sd={pc};
    ID3D11Buffer *cb;
    OK(d->CreateBuffer(&bd,&sd,&cb));
    c->CSSetConstantBuffers(0,1,&cb);
    D3D11_TEXTURE2D_DESC td={8,8,1,1,DXGI_FORMAT_R32G32B32A32_FLOAT,{1,0},D3D11_USAGE_DEFAULT,D3D11_BIND_SHADER_RESOURCE};
    for(int slot=0;slot<3;slot++){
        float data[8][8][4]={};
        for(int y=0;y<8;y++)for(int x=0;x<8;x++){
            float *v=data[y][x];
            if(slot==0) v[0]=.2f;
            if(slot==1) v[0]=y==3 ? NAN : 1;
            if(slot==2) {
                // x5 is the jitter-corrected lookup. Row 1 only has a compatible x4.
                v[0]=x==5 ? -1.f : 2.f;
                v[2]=y==2 || (y==1 && x==5) ? .02f : .2f;
                v[3]=1;
            }
        }
        sd={data,8*16};
        ID3D11Texture2D *t;
        OK(d->CreateTexture2D(&td,&sd,&t));
        ID3D11ShaderResourceView *v;
        OK(d->CreateShaderResourceView(t,nullptr,&v));
        c->CSSetShaderResources(slot,1,&v);
    }
    td.BindFlags=D3D11_BIND_UNORDERED_ACCESS;
    ID3D11Texture2D *out[2],*read;
    ID3D11UnorderedAccessView *views[2];
    for(int i=0;i<2;i++){
        td.Format=i ? DXGI_FORMAT_R32G32B32A32_FLOAT : DXGI_FORMAT_R32G32_FLOAT;
        OK(d->CreateTexture2D(&td,nullptr,&out[i]));
        OK(d->CreateUnorderedAccessView(out[i],nullptr,&views[i]));
    }
    c->CSSetUnorderedAccessViews(0,2,views,nullptr);
    c->Dispatch(1,1,1);
    td.Format=DXGI_FORMAT_R32G32_FLOAT;
    td.Usage=D3D11_USAGE_STAGING;
    td.BindFlags=0;
    td.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
    OK(d->CreateTexture2D(&td,nullptr,&read));
    c->CopyResource(read,out[0]);
    D3D11_MAPPED_SUBRESOURCE map;
    OK(c->Map(read,0,D3D11_MAP_READ,0,&map));
    float expected[]={0,3,1,0};
    for(int y=0;y<4;y++){
        float value=((float*)((char*)map.pData+map.RowPitch*y))[6];
        printf("row %d velocity %.2f expected %.2f\n",y,value,expected[y]);
        if(!(fabsf(value-expected[y])<.001f))return 2;
    }
    c->Unmap(read,0);
    puts("passed");
}
