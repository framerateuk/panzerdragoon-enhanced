// Everything the game shows is a 16-bit (5-6-5) picture: they all lie in one buffer.
ByteAddressBuffer data : register(t0);

struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; uint4 info : INFO; };
// info: offset of the picture in the buffer (with one more dot around it), its width, height, flags; SOLID: colour; FADE: what stays of the picture, what is added
struct P { float4 pos : SV_Position; float2 uv : TEXCOORD0; nointerpolation uint4 info : INFO; };
struct Out { float4 add : SV_Target0; float4 keep : SV_Target1; };

static const uint HOLES = 1;   // colour 0 is not drawn
static const uint SHARP = 2;   // square pixels with smooth edges, else bilinear
static const uint RED = 4;     // all the red there is
static const uint PALE = 8;    // three quarters of the way to white
static const uint HALF = 12;   // half as bright
static const uint MESH = 16;   // every other pixel
static const uint SOLID = 32;
static const uint FADE = 64;
static const uint KEYED = 128; // the colour F81Fh is not drawn
static const uint PLANE = 256; // the water or ground, drawn from its own picture
static const uint REAL = 512;  // ... where the camera sees it
static const uint DEEP = 2048; // a film: 32 bits a dot
static const uint BELOW = 1024; // ... and only below the horizon

// The buffer begins with: where the game's picture is on the screen (x, y), pixels per dot of it, 1: half transparent things are a mesh;
// 1: ripples, their clock.
Texture2D ground : register(t2);
SamplerState repeated : register(s2);
// (the same colours all over, however far away)
float3 far_away() { return ground.SampleLevel(repeated, 0.5, 8).rgb; }

float3 surface(float2 t, float2 dx, float2 dy, bool sharp) {
    float light = 1;
    float2 ripples = asfloat(data.Load2(16));
    if (ripples.x > 0) {
        // (whole waves over the picture's 256 texels, as it is repeated)
        float4 a = float4(dot(t, float2(7, 12)), dot(t, float2(-10, 9)), dot(t, float2(19, -5)), dot(t, float2(4, -23))) * (6.2831853 / 256) + ripples.y * float4(1.1, 1.5, 1.9, 2.3);
        float4 s = sin(a), c = cos(a);
        // (square texels stay square)
        if (!sharp) t += 0.5 * float2(s.x - s.y + 0.6 * s.z, c.x + c.y + 0.6 * s.w);
        light += 0.025 * (c.x + s.y + c.z + s.w);
    }
    if (sharp) {
        float2 width = clamp(abs(dx) + abs(dy), 0.0001, 1), b = floor(t - 0.5);
        t = b + 0.5 + saturate((t - 0.5 - b - 0.5) / width + 0.5);
    }
    return ground.SampleGrad(repeated, t / 256, dx / 256, dy / 256).rgb * light;
}

// Where the ray of a place on the screen meets the surface, in texels; z: how far below the horizon.
float3 meets(float2 at) {
    float3 p = float3((at - asfloat(data.Load2(0))) / asfloat(data.Load(8)) - float2(320, 200), 1);
    float depth = dot(asfloat(data.Load3(64)), p);
    return float3(float2(dot(asfloat(data.Load3(32)), p), dot(asfloat(data.Load3(48)), p)) / max(depth, 1e-7), depth);
}
float4 real_surface(float2 at, bool below, bool sharp) {
    float3 m = meets(at);
    float edge = 1;
    if (below) {
        // (the horizon's edge, one pixel soft)
        float2 slope = asfloat(data.Load2(64)) / asfloat(data.Load(8));
        edge = saturate(m.z / length(slope) + 0.5);
        if (edge == 0) return 0;
    }
    float2 dx = meets(at + float2(1, 0)).xy - m.xy, dy = meets(at + float2(0, 1)).xy - m.xy;
    float3 c = far_away();
    if (m.z > 1e-6) {
        float2 t = m.xy + float2(asfloat(data.Load(44)), asfloat(data.Load(60)));
        // (in Episode 1, at its true size a texel is large: the same picture four times as fine, as the game shows it, is laid over it)
        float3 fine = asfloat(data.Load(76)) * 0.7 * (surface(t * 4 + 95, dx * 4, dy * 4, sharp) - c);
        c = surface(t, dx, dy, sharp) + fine;
    }
    return float4(saturate(c), 1) * edge;
}

float meshed(float2 at) {
    float3 head = asfloat(data.Load3(0));
    if (asfloat(data.Load(12)) == 0) return 0.5;
    // (drawn small for a CRT filter: pixels and dots only agree at the game's own size)
    if (head.z < 2 && head.z != 1) return 0.5;
    // (-1..1 over the dots, its edges about a pixel wide)
    float2 t = (at - head.xy) / head.z + 0.5;
    float2 wave = clamp((0.5 - abs(frac(t / 2) * 2 - 1)) * max(head.z, 2), -1, 1);
    return 0.5 + 0.5 * wave.x * wave.y;
}

P vs_main(V v) { P p; p.pos = v.pos; p.uv = v.uv; p.info = v.info; return p; }

float3 bytes(uint c) { return float3(c & 255, (c >> 8) & 255, (c >> 16) & 255) / 255; }

float4 texel(int2 p, uint4 i) {
    p = clamp(p, -1, int2(i.yz));
    if (i.w & DEEP) return float4(bytes(data.Load(i.x + ((p.y + 1) * (i.y + 2) + p.x + 1) * 4)), 1);
    uint at = i.x + ((p.y + 1) * (i.y + 2) + p.x + 1) * 2;
    uint c = (data.Load(at & ~3u) >> (8 * (at & 2))) & 0xffff;
    if (c == 0 && (i.w & HOLES)) return 0;
    if (c == 0xf81f && (i.w & KEYED)) return 0;
    float3 rgb = float3(c >> 11, (c >> 5) & 63, c & 31) / float3(31, 63, 31);
    uint how = i.w & HALF;
    if (how == RED) rgb.r = 1; else if (how == PALE) rgb = 1 - (1 - rgb) / 4; else if (how == HALF) rgb /= 2;
    return float4(rgb, 1);
}

float4 smooth_at(float2 uv, uint4 i, float2 width) {
    float2 t = uv - 0.5;
    int2 b = int2(floor(t));
    float2 f = t - b;
    if (i.w & SHARP) f = saturate((f - 0.5) / width + 0.5);
    return lerp(lerp(texel(b, i), texel(b + int2(1, 0), i), f.x),
                lerp(texel(b + int2(0, 1), i), texel(b + 1, i), f.x), f.y);
}

Out ps_main(P p) {
    Out o;
    if (p.info.w & FADE) {
        o.add = float4(bytes(p.info.y), 1);
        o.keep = float4(bytes(p.info.x), 0);
        return o;
    }
    float4 c;
    if (p.info.w & SOLID) {
        c = float4(bytes(p.info.x), 1);
    } else if (p.info.w & PLANE) {
        bool sharp = (p.info.w & SHARP) != 0;
        c = p.info.w & REAL ? real_surface(p.pos.xy, (p.info.w & BELOW) != 0, sharp) : float4(saturate(surface(p.uv, ddx(p.uv), ddy(p.uv), sharp)), 1);
    } else {
        float2 dx = ddx(p.uv), dy = ddy(p.uv);
        float2 width = clamp(abs(dx) + abs(dy), 0.0001, 1);
        int nx = clamp((int)ceil(length(dx) - 0.05), 1, 4);
        int ny = clamp((int)ceil(length(dy) - 0.05), 1, 4);
        float4 sum = 0;
        [loop] for (int y = 0; y < ny; y++)
            [loop] for (int x = 0; x < nx; x++)
                sum += smooth_at(p.uv + dx * ((x + 0.5) / nx - 0.5) + dy * ((y + 0.5) / ny - 0.5), p.info, width);
        c = sum / (nx * ny);
    }
    if (p.info.w & MESH) c *= meshed(p.pos.xy);
    o.add = c;
    o.keep = 1 - c.a;
    return o;
}

// The finished picture (and what lies over it) onto the window.
Texture2D whole : register(t1);
SamplerState linear_at : register(s0);
SamplerState nearest_at : register(s1);
float4 ps_copy(P p) : SV_Target { return p.info.x ? whole.Sample(nearest_at, p.uv) : whole.Sample(linear_at, p.uv); }
