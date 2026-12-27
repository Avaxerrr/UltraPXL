// Adaptive homogeneity-directed demosaicing of a Bayer band. Each group
// writes 16x16 pixels. Successively smaller halos carry the two candidate
// directions through green, RGB/Lab, homogeneity and the final 3x3 vote.
// The CPU supplies the five-pixel border. All lanes reach all barriers.

StructuredBuffer<uint2> source : register(t0);
StructuredBuffer<float> lookup : register(t1);
RWStructuredBuffer<uint2> outputPixels : register(u0);
cbuffer Params : register(b0) {
    int w;
    int h;
    uint mask;
    int padding;
    float4 xyz0;
    float4 xyz1;
    float4 xyz2;
};
groupshared int2 greens[484];
groupshared int3 colors[800];
groupshared int3 labs[800];
groupshared int2 hom[324];
int channel(int x, int y) { return (mask >> ((((y & 7) * 2) + (x & 1)) * 2)) & 3; }
int value(int idx, int c) {
    uint2 p = source[clamp(idx, 0, w * h - 1)];
    return c == 0 ? (p.x & 65535u) : c == 1 ? (p.x >> 16) : (p.y & 65535u);
}
int greenAt(int idx, int c, int d) {
    int a = value(idx - d, 1), b = value(idx + d, 1);
    return clamp(
        (2 * (a + b + value(idx, c)) - value(idx - 2 * d, c) - value(idx + 2 * d, c)) >> 2,
        min(a, b), max(a, b));
}
// Preserve the CPU order of operations before quantizing the Lab lookup.
float component(float4 row, int3 rgb) {
    precise float f = 0.5f;
    f += row.x * float(rgb.x);
    f += row.y * float(rgb.y);
    f += row.z * float(rgb.z);
    return lookup[clamp(int(f), 0, 65535)];
}
int3 lab(int3 rgb) {
    precise float X = component(xyz0, rgb), Y = component(xyz1, rgb), Z = component(xyz2, rgb);
    precise float3 v = float3(64 * (116 * Y - 16), 32000 * (X - Y), 12800 * (Y - Z));
    return (int3)v;
}
int green(int u, int dir) { return greens[u][dir]; }
int2 delta(int i, int j) {
    int3 v = labs[i] - labs[j];
    return int2(abs(v.x), v.y * v.y + v.z * v.z);
}
int vote(int i, int2 eps) {
    return int(all(delta(i, i - 1) <= eps)) + int(all(delta(i, i + 1) <= eps)) +
           int(all(delta(i, i - 20) <= eps)) + int(all(delta(i, i + 20) <= eps));
}
[numthreads(16, 16, 1)] void main(uint3 id : SV_DispatchThreadID, uint3 block : SV_GroupID,
                                  uint thread : SV_GroupIndex) {
    int2 base = int2(block.xy) * 16;
    for (uint u = thread; u < 484; u += 256) {
        int2 xy = base + int2(u % 22, u / 22) - 3;
        int index = xy.y * w + xy.x, c = channel(xy.x, xy.y);
        int2 g;
        if (c == 1)
            g = value(index, 1);
        else
            g = int2(greenAt(index, c, 1), greenAt(index, c, w));
        greens[u] = g;
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint v = thread; v < 400; v += 256) {
        int2 a = int2(v % 20, v / 20);
        int2 xy = base + a - 2;
        int index = xy.y * w + xy.x, c = channel(xy.x, xy.y), u = (a.y + 1) * 22 + a.x + 1;
        [unroll] for (int dir = 0; dir < 2; dir++) {
            int g = green(u, dir);
            int red, blue;
            if (c == 1) {
                int up = channel(xy.x, xy.y + 1);
                int horiz = g + ((value(index - 1, 2 - up) + value(index + 1, 2 - up) -
                                  green(u - 1, dir) - green(u + 1, dir)) >>
                                 1);
                int vert = g + ((value(index - w, up) + value(index + w, up) -
                                 green(u - 22, dir) - green(u + 22, dir)) >>
                                1);
                red = up == 0 ? vert : horiz;
                blue = up == 0 ? horiz : vert;
            } else {
                int other = g + ((value(index - w - 1, 2 - c) + value(index - w + 1, 2 - c) +
                                  value(index + w - 1, 2 - c) + value(index + w + 1, 2 - c) -
                                  green(u - 23, dir) - green(u - 21, dir) - green(u + 21, dir) -
                                  green(u + 23, dir) + 1) >>
                                 2);
                int known = value(index, c);
                red = c == 0 ? known : other;
                blue = c == 0 ? other : known;
            }
            int3 rgb = clamp(int3(red, g, blue), 0, 65535);
            colors[v + dir * 400] = rgb;
            labs[v + dir * 400] = lab(rgb);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint s = thread; s < 324; s += 256) {
        int i = (s / 18 + 1) * 20 + s % 18 + 1, j = i + 400;
        int2 eps =
            min(max(delta(i, i - 1), delta(i, i + 1)), max(delta(j, j - 20), delta(j, j + 20)));
        hom[s] = int2(vote(i, eps), vote(j, eps));
    }
    GroupMemoryBarrierWithGroupSync();
    if (id.x >= uint(w) || id.y >= uint(h))
        return;
    uint k = id.y * w + id.x;
    uint2 packed = source[k];
    if (id.x >= 5 && id.y >= 5 && id.x + 5 < uint(w) && id.y + 5 < uint(h)) {
        int x = thread % 16, y = thread / 16;
        int2 votes = 0;
        [unroll] for (int dy = 0; dy < 3; dy++) {
            [unroll] for (int dx = 0; dx < 3; dx++) {
                votes += hom[(y + dy) * 18 + x + dx];
            }
        }
        int a = (y + 2) * 20 + x + 2;
        int3 rgb = votes.x == votes.y ? (colors[a] + colors[a + 400]) >> 1
                                      : colors[a + (votes.y > votes.x ? 400 : 0)];
        packed = uint2(rgb.x | (rgb.y << 16), rgb.z | (packed.y & 0xffff0000));
    }
    outputPixels[k] = packed;
}
