struct Globals {
    view: mat4x4f, light: mat4x4f,
    eye: vec4f, sun: vec4f, tint: vec4f, modes: vec4f,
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

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}
@vertex fn vs(@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) uv:vec2f)->Out{
    return Out(g.view*vec4f(pos,1),pos,normal,uv);
}
@vertex fn shadow(@location(0) pos:vec3f,@location(2) uv:vec2f)->Out{
    return Out(g.light*vec4f(pos,1),pos,vec3f(0),uv);
}
@fragment fn cut(i:Out){
    if textureSample(albedo,linear,i.uv).a < 0.5 && mat.flags.x != 0.0 {discard;}
}
fn unit(v:vec3f)->vec3f{return v*inverseSqrt(max(dot(v,v),1e-16));}
@fragment fn fs(i:Out)->@location(0) vec4f{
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
    if g.modes.y>0.0 && mat.flags.y>0.0{return vec4f(1,0,0.65,1);}
    if mat.flags.x==3.0 && base.a<0.5 {discard;}
    var visibility=1.0;
    if g.modes.z>0.0{
        let proj=g.light*vec4f(i.pos,1);
        let p=proj.xy*vec2f(0.5,-0.5)+0.5;
        var sum=0.0;
        for(var j=-1;j<=1;j++){for(var k=-1;k<=1;k++){
            sum+=textureSampleCompareLevel(depth,compare,p+vec2f(f32(j),f32(k))/1024.0,proj.z-0.001);
        }}
        visibility=0.25+sum/12.0;
    }
    let l=g.sun.xyz;
    let diffuse=max(dot(n,l),0.0);
    let highlight=pow(max(dot(n,unit(l+eye)),0.0),max(1.0,mat.lighting.x*(0.5+gloss.g)));
    let reflection=reflect(-eye,n);
    let sky=mix(vec3f(0.035,0.03,0.026),g.tint.rgb,0.5+0.5*reflection.z);
    let strip=pow(max(0.0,1.0-abs(reflection.z-0.45)),16.0);
    let fresnel=pow(1.0-clamp(dot(n,eye),0.0,1.0),5.0);
    let direct=(base.rgb*diffuse+highlight*mat.flags.w*(0.08+gloss.r*2.0))*g.tint.rgb*g.sun.w*visibility;
    let indirect=base.rgb*g.tint.w+(sky+strip)*(gloss.r+fresnel*mat.lighting.y)*mat.flags.w*g.tint.w+base.rgb*mat.lighting.z;
    let alpha=select(1.0,base.a,mat.flags.x==1.0||mat.flags.x==2.0);
    return vec4f(select(direct+indirect,vec3f(0.25,0.8,1.0),g.modes.w>0.0),alpha);
}
