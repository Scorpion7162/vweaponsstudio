struct Globals {
    view: mat4x4f, light: mat4x4f,
    eye: vec4f, sun: vec4f, tint: vec4f, modes: vec4f, environment: array<vec4f,9>,
    bounds: vec4f, pick: vec4f, bones: array<vec4f,3072>,
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var compare: sampler_comparison;
@group(1) @binding(0) var linear: sampler;
@group(1) @binding(1) var albedo: texture_2d<f32>;
@group(1) @binding(2) var bump: texture_2d<f32>;
@group(1) @binding(3) var spec: texture_2d<f32>;
struct Material { flags: vec4f, lighting: vec4f, }
@group(1) @binding(4) var<uniform> mat: Material;

// Real spherical harmonics through band 2, in world space.
fn radiance(d:vec3f, band1:f32, band2:f32)->vec3f {
    let c=g.environment;
    let first=c[1].rgb*d.y+c[2].rgb*d.z+c[3].rgb*d.x;
    let second=c[4].rgb*d.x*d.y+c[5].rgb*d.y*d.z+c[6].rgb*(3.0*d.z*d.z-1.0)
        +c[7].rgb*d.x*d.z+c[8].rgb*(d.x*d.x-d.y*d.y);
    return max(vec3f(0),c[0].rgb+first*band1+second*band2);
}
struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) light_pos: vec4f,
    @location(4) @interpolate(flat) part: u32,
}
struct Vertex {
    @location(0) pos:vec3f, @location(1) normal:vec3f, @location(2) uv:vec2f,
    @location(3) joints:vec4u, @location(4) weights:vec4u,
}
fn transform(v:Vertex)->Out {
    var p=v.pos;
    var n=v.normal;
    let weights=vec4f(v.weights);
    let total=dot(weights,vec4f(1));
    if g.bounds.w>0 && total>0 {
        let source=vec4f(p*g.bounds.w+g.bounds.xyz,1);
        var x=vec4f(0);
        var y=vec4f(0);
        var z=vec4f(0);
        for(var i=0u;i<4u;i++){
            let b=3u*v.joints[i];
            x+=g.bones[b]*weights[i];
            y+=g.bones[b+1u]*weights[i];
            z+=g.bones[b+2u]*weights[i];
        }
        p=(vec3f(dot(x,source),dot(y,source),dot(z,source))/total-g.bounds.xyz)/g.bounds.w;
        n=unit(vec3f(dot(x.xyz,n),dot(y.xyz,n),dot(z.xyz,n)));
    }
    return Out(g.view*vec4f(p,1),p,n,v.uv,g.light*vec4f(p,1),0u);
}
@vertex fn vs(v:Vertex)->Out { return transform(v); }
@vertex fn pick_vs(v:Vertex,@builtin(instance_index) part:u32)->Out {
    var i=transform(v);
    // Center a single pixel at the pointer, retaining the original texture derivatives.
    i.clip=vec4f((i.clip.xy-g.pick.xy*i.clip.w)*g.pick.zw,i.clip.zw);
    i.part=part;
    return i;
}
@vertex fn shadow(v:Vertex)->Out {
    var result=transform(v);
    result.clip=result.light_pos;
    return result;
}
@fragment fn cut(i:Out){
    if textureSample(albedo,linear,i.uv).a < 0.5 && mat.flags.x != 0.0 {discard;}
}
fn unit(v:vec3f)->vec3f{return v*inverseSqrt(max(dot(v,v),1e-16));}
@fragment fn fs(i:Out)->@location(0) vec4f{ return shade(i); }
@fragment fn pick_fs(i:Out)->@location(0) u32{
    if shade(i).a==0.0 {discard;}
    return i.part;
}
fn shade(i:Out)->vec4f{
    if g.modes.w>0.0 {return vec4f(0.25,0.8,1.0,1.0);}
    let base=textureSample(albedo,linear,i.uv);
    let map=textureSample(bump,linear,i.uv).xyz;
    let gloss=textureSample(spec,linear,i.uv).rgb;
    let x=dpdx(i.pos); let y=dpdy(i.pos);
    let u=dpdx(i.uv); let v=dpdy(i.uv);
    let eye=unit(g.eye.xyz-i.pos);
    var n=unit(select(cross(x,y),i.normal,dot(i.normal,i.normal)>0.001));
    if dot(n,eye)<0.0 {n=-n;}
    let a=cross(y,n); let b=cross(n,x);
    let t=unit(a*u.x+b*v.x); let bit=unit(a*u.y+b*v.y);
    let xy=(map.xy*2.0-1.0)*mat.flags.z;
    n=unit(n*sqrt(max(0.001,1.0-dot(xy,xy)))+t*xy.x+bit*xy.y);
    let mode=u32(g.modes.x);
    if mode==1u{return vec4f(base.rgb,1);}
    if mode==2u{return vec4f(vec3f(base.a),1);}
    if mode==3u{return vec4f(map,1);}
    if mode==4u{return vec4f(gloss,1);}
    if mode==5u{return vec4f(n*0.5+0.5,1);}
    if mode==6u{
        let cell=floor(i.uv*16.0);
        let checker=fract((cell.x+cell.y)*0.5)*1.2+0.2;
        return vec4f(checker*vec3f(fract(i.uv),1.0),1);
    }
    if g.modes.y>0.0 && mat.flags.y>0.0{return vec4f(1,0,0.65,1);}
    if mat.flags.x==3.0 && base.a<0.5 {discard;}
    var visibility=1.0;
    if g.modes.z>0.0{
        let proj=i.light_pos;
        let p=proj.xy*vec2f(0.5,-0.5)+0.5;
        var sum=0.0;
        for(var j=-1;j<=1;j++){for(var k=-1;k<=1;k++){
            sum+=textureSampleCompareLevel(depth,compare,p+vec2f(f32(j),f32(k))/1024.0,proj.z-0.001);
        }}
        visibility=0.25+sum/12.0;
    }
    let l=g.sun.xyz;
    let diffuse=max(dot(n,l),0.0);
    // GGX microfacet lobe. Convert the original specular exponent to roughness.
    let half_dir=unit(l+eye);
    let nh=clamp(dot(n,half_dir),0.0,1.0);
    let nv=clamp(dot(n,eye),0.001,1.0);
    let vh=clamp(dot(eye,half_dir),0.0,1.0);
    let a2=clamp(2.0/(2.0+mat.lighting.x*(0.5+gloss.g)),0.002,1.0);
    let denom=1.0+nh*nh*(a2-1.0);
    let distribution=a2/(3.141593*denom*denom);
    let k=0.5*sqrt(a2);
    let geometry=diffuse/max(0.001,mix(diffuse,1.0,k)*mix(nv,1.0,k));
    let f0=0.04+0.36*gloss.r;
    let highlight=distribution*geometry*0.25*mix(f0,1.0,pow(1.0-vh,5.0));
    let reflection=reflect(-eye,n);
    let sky=mix(vec3f(0.035,0.03,0.026),g.tint.rgb,0.5+0.5*reflection.z);
    let strip=pow(max(0.0,1.0-abs(reflection.z-0.45)),16.0);
    let fresnel=pow(1.0-clamp(dot(n,eye),0.0,1.0),5.0);
    let direct=(base.rgb*diffuse+highlight*mat.flags.w)*g.tint.rgb*g.sun.w*visibility;
    var ambient=vec3f(g.tint.w);
    var reflected=(sky+strip)*g.tint.w;
    if g.environment[0].w>0.0 {
        ambient=radiance(n,0.666667,0.25);
        reflected=radiance(reflection,1.0-a2*0.33,1.0-a2*0.75);
    }
    let indirect=base.rgb*ambient+reflected*(gloss.r+fresnel*mat.lighting.y)*mat.flags.w+base.rgb*mat.lighting.z;
    let alpha=select(1.0,base.a,mat.flags.x==1.0||mat.flags.x==2.0);
    let hdr=select(select(direct+indirect,direct,mode==7u),indirect,mode==8u);
    let above=max(hdr-0.8,vec3f(0.0));
    let mapped=min(hdr,vec3f(0.8))+above/(1.0+above*5.0);
    return vec4f(mapped,alpha);
}
