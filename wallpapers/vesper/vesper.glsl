// Vesper: Iridescent Forms. An impossible ribbon of iridescent metal, lit by soft boxes.
// The light of this shader is linear, so the colours of the manifest are turned linear first.
#define ice pow(accent, vec3(2.2))
#define ground pow(background, vec3(2.2))
// The key light: the hue of the foreground at full strength.
#define key (pow(foreground, vec3(2.2)) / max(max(pow(foreground.r, 2.2), pow(foreground.g, 2.2)), max(pow(foreground.b, 2.2), 0.001)))
const float PI = 3.14159265359;
const float TAU = 6.28318530718;
mat2 rot(float a) { float c=cos(a), s=sin(a); return mat2(c,s,-s,c); }
float sq(float x){return x*x;}
float hash(vec2 p) { return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453); }
float roundedBox(vec2 p,vec2 b,float r){vec2 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
vec3 localPos(vec3 p,float t,vec2 mouse){
    p.xz=rot(0.21+0.20*sin(t)+mouse.x)*p.xz;
    p.yz=rot(0.39+0.14*cos(t)+mouse.y)*p.yz;
    p.xy=rot(-0.25+0.16*sin(t*2.))*p.xy;
    return p;
}
vec3 ribbonCoords(vec3 p,float t,vec2 mouse){
    p=localPos(p,t,mouse);
    float a=atan(p.y,p.x);
    float r=length(p.xy);
    float radius=1.03+0.15*cos(3.*a+t)+0.07*sin(2.*a-t);
    vec2 q=vec2(r-radius,p.z-0.25*sin(3.*a-t));
    q=rot(1.5*a+0.35*sin(3.*a+t)+0.42*sin(t))*q;
    return vec3(q,a);
}
vec3 innerCoords(vec3 p,float t,vec2 mouse){
    p=localPos(p,t,mouse);
    p.xz=rot(0.70+0.20*sin(t))*p.xz;
    p.yz=rot(-0.45+0.12*cos(t))*p.yz;
    float a=atan(p.y,p.x);
    vec2 q=vec2(length(p.xy)-0.58-0.045*cos(3.*a-t),p.z-0.065*sin(3.*a+t));
    q=rot(-1.5*a+0.32*sin(t))*q;
    return vec3(q,a);
}
float outerDist(vec3 p,float t,vec2 mouse){
    vec3 q=ribbonCoords(p,t,mouse);
    float width=0.37+0.065*cos(6.*q.z+2.*t);
    return roundedBox(q.xy,vec2(width,0.052),0.045)*0.46;
}
float innerDist(vec3 p,float t,vec2 mouse){
    vec3 q=innerCoords(p,t,mouse);
    return roundedBox(q.xy,vec2(0.11,0.028),0.023)*0.46;
}
float scene(vec3 p,float t,vec2 mouse){return min(outerDist(p,t,mouse),innerDist(p,t,mouse));}
vec3 normalAt(vec3 p,float t,vec2 mouse){
    vec2 e=vec2(0.0015,-0.0015);
    return normalize(e.xyy*scene(p+e.xyy,t,mouse)+e.yyx*scene(p+e.yyx,t,mouse)+e.yxy*scene(p+e.yxy,t,mouse)+e.xxx*scene(p+e.xxx,t,mouse));
}
float softbox(vec3 r,vec3 dir,float power){return pow(max(dot(r,normalize(dir)),0.),power);}
vec3 environment(vec3 r){
    vec3 c=ground*2.7+0.07*vec3(0.34,0.48,0.8)*max(r.y,0.);
    c+=ice*1.5*softbox(r,vec3(-0.8,0.95,0.65),7.);
    c+=key*2.8*softbox(r,vec3(-0.25,1.0,0.35),36.);
    c+=rose*1.25*softbox(r,vec3(0.9,-0.2,0.65),12.);
    c+=gold*1.6*softbox(r,vec3(0.85,0.35,-0.65),18.);
    c+=ice*0.72*softbox(r,vec3(-0.75,-0.6,-0.7),15.);
    // Long strip lights reveal the curved surfaces of the sculpture.
    c+=vec3(0.65,0.80,1.0)*0.55*exp(-sq((r.x+0.44+0.25*r.y)*14.))*smoothstep(-0.6,0.3,r.y);
    c+=vec3(1.,0.78,0.68)*0.75*exp(-sq((r.x-0.56+0.22*r.y)*24.))*smoothstep(-0.8,0.4,r.z);
    return c;
}
vec3 tonemap(vec3 c){return clamp((c*(2.51*c+0.03))/(c*(2.43*c+0.59)+0.14),0.,1.);}
void mainImage(out vec4 fragColor,in vec2 fragCoord){
    vec2 uv=(fragCoord-0.5*iResolution.xy)/iResolution.y;
    float aspect=iResolution.x/iResolution.y;
    float t=TAU*iTime/3600.*floor(5.*max(1.,speed)+0.5);
    vec2 mouse=(iMouse.xy/iResolution.xy-0.5)*parallax*0.20;
    vec2 centre=vec2(0.055*min(aspect,1.8),0.045);
    vec2 u=uv-centre;
    float vign=exp(-2.2*dot(uv,uv));
    vec3 col=ground+ground*1.6*vign;
    col+=ice*0.028*exp(-3.4*dot(u-vec2(-0.26,0.24),u-vec2(-0.26,0.24)));
    col+=rose*0.019*exp(-5.0*dot(u-vec2(0.31,-0.21),u-vec2(0.31,-0.21)));
    // A broad, defocused pool of light beneath the floating object.
    col+=ice*0.022*exp(-8.*u.x*u.x-90.*sq(u.y+0.39));
    col*=0.74+0.26*exp(-2.0*dot(uv,uv));
    vec3 ro=vec3(0.,0.,4.7);
    vec3 rd=normalize(vec3(u*2.85,-3.6));
    float travel=0.; float d=0.; float closest=10.; bool hit=false;
    // Intersect a bounding sphere first to avoid tracing empty desktop pixels.
    float b=dot(ro,rd); float disc=b*b-dot(ro,ro)+2.35*2.35;
    // The form and its glow are inside a smaller ball. A ray that misses it is not traced,
    // and a ray ends where it leaves it. The start stays at the large sphere, so the steps
    // of a ray fall where they always did.
    float reach=b*b-dot(ro,ro)+1.9*1.9;
    if(reach>0.){
        travel=max(0.,-b-sqrt(disc));
        float endDist=-b+sqrt(reach);
        for(int i=0;i<150;i++){
            vec3 p=ro+travel*rd;
            d=scene(p,t,mouse); closest=min(closest,d);
            if(d<0.00055){hit=true;break;}
            travel+=max(d,0.0004);
            if(travel>endDist){break;}
        }
        if(hit){
            vec3 p=ro+travel*rd;
            vec3 n=normalAt(p,t,mouse);
            bool inner=innerDist(p,t,mouse)<outerDist(p,t,mouse);
            vec3 q=ribbonCoords(p,t,mouse);
            if(inner){q=innerCoords(p,t,mouse);}
            float face=clamp(dot(n,-rd),0.,1.);
            float fres=pow(1.-face,3.);
            float a=q.z;
            float grain=sin(q.x*155.+sin(a*16.)*0.55)*0.5+0.5;
            float micro=0.94+0.06*grain;
            // Thin-film colour shifts with both the surface angle and its curvature.
            float phase=2.8*face+1.5*cos(2.*a)+2.3*q.x+0.22*sin(t);
            vec3 film=0.58+0.42*cos(phase+vec3(0.,2.094,4.188));
            vec3 tint=mix(vec3(0.40,0.54,0.76),film,0.58);
            vec3 reflected=environment(reflect(rd,n));
            vec3 light=normalize(vec3(-0.65,0.9,0.7));
            float diff=max(dot(n,light),0.);
            float rim=pow(1.-face,5.);
            vec3 base=reflected*mix(tint,vec3(0.95),0.28+0.48*fres)*micro;
            base+=tint*(0.045+0.10*diff);
            base+=ice*rim*0.13;
            float width=0.37+0.065*cos(6.*a+2.*t);
            if(inner){width=0.11; base=base*vec3(1.0,0.85,0.68)+gold*0.055;}
            float edge=abs(abs(q.x)-(width-0.018));
            float seam=exp(-edge*edge*8500.);
            base+=mix(gold,ice,0.5+0.5*sin(a*2.+t))*seam*0.36*glow;
            // A second fine engraved line just inside each polished edge.
            float line=exp(-sq((abs(q.x)-(width-0.055))*190.));
            base=mix(base,base*0.48+0.025,line*0.64);
            col=base*contrast;
        }else{
            col+=ice*0.06*exp(-closest*125.)*glow;
        }
    }
    col=tonemap(col);
    col=pow(col,vec3(0.4545));
    col+=(hash(fragCoord)-0.5)*0.007;
    fragColor=vec4(clamp(col,0.,1.),1.);
}
