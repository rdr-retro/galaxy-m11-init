#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <time.h>
#include <unwind.h>
typedef struct { uint32_t tag; uint16_t mv, hv; const char *id, *name, *author; void *methods, *dso; uint32_t res[25]; } hw_module;
struct info { int facing, orientation; uint32_t device_version; const void *chars; int cost; char **conf; size_t nconf; };
typedef struct { hw_module c; int (*num)(void); int (*info)(int, struct info *); int (*cbs)(const void *); void (*vtag)(void *); int (*open_legacy)(const void*,const char*,uint32_t,void**); int (*torch)(const char*,int); int (*init)(void); void *r[5]; } cam_module;
static double ms(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
static void donde(const char*q,uintptr_t a){Dl_info i;if(dladdr((void*)a,&i)&&i.dli_fname)printf("  %s %s+0x%x %s\n",q,i.dli_fname,(unsigned)(a-(uintptr_t)i.dli_fbase),i.dli_sname?i.dli_sname:"");else printf("  %s 0x%x\n",q,(unsigned)a);}
#include <ucontext.h>
static void cae(int s,siginfo_t*i,void*u){ucontext_t*c=u;printf("SEÑAL %d en %p\n",s,i->si_addr);donde("pc",c->uc_mcontext.arm_pc);donde("lr",c->uc_mcontext.arm_lr);uint32_t*sp=(uint32_t*)c->uc_mcontext.arm_sp;for(int k=0,n=0;k<400&&n<14;k++){Dl_info d;if(dladdr((void*)sp[k],&d)&&d.dli_fname&&strstr(d.dli_fname,".so")){donde("pila",sp[k]);n++;}}_exit(9);}

#include "apex.h"
#include <pthread.h>
#include <poll.h>
typedef struct {size_t index;uint32_t tag;uint8_t type;size_t count;union{const uint8_t*u8;const int32_t*i32;const float*f;const int64_t*i64;}d;} entry;
typedef struct {uint32_t tag,version;void*module;uint32_t res[12];int(*close)(void*);} hw_device;
typedef struct {int type;uint32_t w,h;int format;uint32_t usage,max;void*priv;int space,rot;const char*phys;void*res[6];} stream;
typedef struct {uint32_t n;stream**s;uint32_t mode;const void*params;} config;
typedef struct {stream*s;const void**buf;int status,acq,rel;} sbuf;
typedef struct {uint32_t frame;const void*set;sbuf*in;uint32_t n;const sbuf*out;uint32_t np;const char**pid;const void**ps;} request;
typedef struct {uint32_t frame;const void*res;uint32_t n;const sbuf*out;const sbuf*in;uint32_t partial;uint32_t np;const char**pid;const void**pm;} result;
typedef struct cbs {void(*res)(const struct cbs*,const result*);void(*not)(const struct cbs*,const void*);void*r[4];} cbs;
typedef struct {int(*init)(void*,const cbs*);int(*conf)(void*,config*);void*reg;const void*(*def)(void*,int);int(*req)(void*,request*);void*vt;void(*dump)(void*,int);int(*flush)(void*);void*r[8];} ops;
typedef struct {hw_device c;ops*o;void*priv;} cam3;
static double t0; static pthread_mutex_t mu=PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t cv=PTHREAD_COND_INITIALIZER;
static int libre[8]={1,1,1,1,1,1,1,1}, nprev, fotolista; static const void*hb[9];
static int (*buscar)(const void*,uint32_t,entry*);
static void on_res(const cbs*c,const result*r){entry e;
 if(r->res&&r->partial>=1&&(r->frame%10==0)){int a=-1,b=-1;long long x=0;int iso=0;if(!buscar(r->res,0x1001f,&e)&&e.count)a=e.d.u8[0];if(!buscar(r->res,0xe0000,&e)&&e.count)x=e.d.i64[0];if(!buscar(r->res,0xe0002,&e)&&e.count)iso=e.d.i32[0];if(a>=0||x)printf("datos %u: ae=%d expos=%lld us iso=%d\n",r->frame,a,x/1000,iso);}
 for(uint32_t i=0;i<r->n;i++){const sbuf*b=&r->out[i];if(b->rel>=0){struct pollfd p={b->rel,POLLIN};poll(&p,1,1000);close(b->rel);}
  pthread_mutex_lock(&mu);int k=b->buf-hb;if(k==8){fotolista=b->status?-1:1;printf("FOTO entregada, estado %d, %.0f ms\n",b->status,ms()-t0);}else{libre[k]=1;nprev++;if(nprev<4||b->status)printf("vista %u estado %d a los %.0f ms\n",r->frame,b->status,ms()-t0);}pthread_cond_broadcast(&cv);pthread_mutex_unlock(&mu);}}
static void on_not(const cbs*c,const void*m){const uint32_t*u=m;if(u[0]==1)printf("AVISO error cuadro %u codigo %u\n",u[2],u[4]);}
static void st(const void*c,int a,int b){} static void st2(const void*c,const char*a,int b){}
static void*(*gf)(void*,int);static void*gd;
#define F(n,...) ((int32_t(*)())gf(gd,n))(__VA_ARGS__)
static const void*reserva(int w,int h,int f,uint64_t prod,uint64_t cons){uint64_t d;const void*b=0;int r=F(2,gd,&d);r|=F(4,gd,d,cons);r|=F(7,gd,d,prod);r|=F(5,gd,d,w,h);r|=F(6,gd,d,f);int r2=F(14,gd,1,&d,&b);if(r||r2)printf("gralloc %dx%d f%x: %d %d\n",w,h,f,r,r2);return b;}
#include <dirent.h>
#include <sys/syscall.h>
static volatile int hecho;
static void pilas(int s,siginfo_t*i,void*u){ucontext_t*c=u;char n[40]="",p[60];snprintf(p,60,"/proc/self/task/%d/comm",gettid());int f=syscall(__NR_openat,-100,p,0,0);if(f>=0){read(f,n,20);close(f);}n[strcspn(n,"\n")]=0;printf("HILO %d %s\n",gettid(),n);donde("pc",c->uc_mcontext.arm_pc);donde("lr",c->uc_mcontext.arm_lr);uint32_t*sp=(uint32_t*)c->uc_mcontext.arm_sp;for(int k=0,q=0;k<250&&q<9;k++){Dl_info d;if((sp[k]&1)&&dladdr((void*)sp[k],&d)&&d.dli_fname&&strstr(d.dli_fname,".so")&&!strstr(d.dli_fname,"libc.so")){donde("pila",sp[k]);q++;}}hecho=1;}
static int limite=20;
static void*vigila(void*x){sleep(limite);printf("== ATASCO\n");struct sigaction a={0};a.sa_sigaction=pilas;a.sa_flags=SA_SIGINFO|SA_RESTART;sigaction(SIGUSR2,&a,0);DIR*d=opendir("/proc/self/task");struct dirent*e;while((e=readdir(d))){int t=atoi(e->d_name);if(t<=0||t==gettid())continue;hecho=0;syscall(__NR_tgkill,getpid(),t,SIGUSR2);for(int k=0;k<200&&!hecho;k++)usleep(1000);}printf("== FIN ATASCO\n");_exit(7);}
int main(int c,char**v){
 if(!getenv("CAM2")){apex("/system/apex/com.android.i18n.apex","com.android.i18n");apex("/system/apex/com.android.vndk.current.apex","com.android.vndk.v30");setenv("CAM2","1",1);setenv("LD_LIBRARY_PATH","/system/lib/bootstrap:/apex/com.android.vndk.v30/lib:/vendor/lib/egl:/vendor/lib/hw:/vendor/lib:/system/lib:/apex/com.android.i18n/lib",1);execv("/proc/self/exe",v);}
 mknod("/dev/media0",S_IFCHR|0666,makedev(250,0));
 pthread_t vg;pthread_create(&vg,0,vigila,0);
 int id=c>1?atoi(v[1]):0; setvbuf(stdout,0,_IONBF,0); struct sigaction a={0};a.sa_sigaction=cae;a.sa_flags=SA_SIGINFO;int S[]={11,6,7,4,8};for(int i=0;i<5;i++)sigaction(S[i],&a,0);
 {void(*q)(int)=dlsym(RTLD_DEFAULT,"android_set_application_target_sdk_version");if(q)q(27);else printf("sin target\n");}
 void*md=dlopen("libcamera_metadata.so",RTLD_NOW|RTLD_GLOBAL);buscar=dlsym(md,"find_camera_metadata_ro_entry");
 void*g=dlopen("/vendor/lib/hw/gralloc.msm8953.so",RTLD_NOW);if(!g){printf("gralloc: %s\n",dlerror());return 1;}
 hw_module*gm=dlsym(g,"HMI");int r=((int(*)(void*,const char*,void**))*(void**)gm->methods)(gm,"gralloc",&gd);printf("gralloc %s v%x abrir=%d\n",gm->name,gm->mv,r);if(r||!gd)return 1;gf=((void**)gd)[17];
 t0=ms();void*h=dlopen("/vendor/lib/hw/camera.msm8953.so",RTLD_NOW);if(!h){printf("%s\n",dlerror());return 1;}
 void**m=(void**)((char*)dlsym(h,"HMI")+128);hw_module*hm=dlsym(h,"HMI");
 int n=((int(*)())m[0])();printf("camaras %d %.0f ms\n",n,ms()-t0);
 void*cb[4]={st,st2,0,0};printf("set_callbacks %d\n",((int(*)(void*))m[3])(cb));
 static void*vt[16];((void(*)(void*))m[4])(vt);int(*sv)(void*)=dlsym(md,"set_camera_metadata_vendor_ops");if(sv)printf("etiquetas propias %d\n",sv(vt));
 int mj=0,W=0,H=0;struct info f={0};for(int i=0;i<n;i++){memset(&f,0,sizeof f);r=((int(*)(int,struct info*))m[2])(i,&f);printf("CAMARA %d: r=%d lado=%d giro=%d v%x\n",i,r,f.facing,f.orientation,f.device_version);entry e;
  if(f.chars&&!buscar(f.chars,0xd000a,&e)){int bw=0,bh=0;printf(" tamaños:");for(size_t k=0;k+3<e.count;k+=4){if(e.d.i32[k+3])continue;if(e.d.i32[k]==0x21&&e.d.i32[k+1]*e.d.i32[k+2]>bw*bh){bw=e.d.i32[k+1];bh=e.d.i32[k+2];}if(e.d.i32[k]==0x23)printf(" %dx%d",e.d.i32[k+1],e.d.i32[k+2]);}printf("\n mayor foto %dx%d\n",bw,bh);if(i==id){W=bw;H=bh;}}
  if(f.chars&&!buscar(f.chars,0x70008,&e)&&i==id)mj=e.d.i32[0];}
 printf("jpeg max %d\n",mj);if(!W)return 1;
 char nm[4];sprintf(nm,"%d",id);cam3*d=0;t0=ms();r=((int(*)(void*,const char*,void**))*(void**)hm->methods)(hm,nm,(void**)&d);printf("abrir %d %.0f ms\n",r,ms()-t0);if(r||!d)return 1;
 cbs k={on_res,on_not};printf("version %x inicializar %d\n",d->c.version,d->o->init(d,&k));
 stream p={0,1280,720,0x23,0x3,0},j={0,W,H,0x21,0x3,0};j.space=0x08c20000;p.space=0x08c20000;stream*ss[2]={&p,&j};config cf={2,ss,0,0};
 double t=ms();r=d->o->conf(d,&cf);printf("configurar %d %.0f ms; vista uso %x max %u; foto uso %x max %u\n",r,ms()-t,p.usage,p.max,j.usage,j.max);if(r)return 1;
 for(int i=0;i<8;i++)hb[i]=reserva(1280,720,0x23,p.usage|0x3,p.usage|0x3);hb[8]=reserva(mj,1,0x21,j.usage|0x3,j.usage|0x3);
 const void*sp=d->o->def(d,1),*sj=d->o->def(d,2);printf("plantillas %p %p\n",sp,sj);
 int N=60;t0=ms();for(int i=0;i<N;i++){int foto=i==45,q=-1;struct timespec w;clock_gettime(CLOCK_REALTIME,&w);w.tv_sec+=4;pthread_mutex_lock(&mu);while(q<0){for(int z=0;z<(p.max&&p.max<8?p.max:8);z++)if(libre[z]){q=z;break;}if(q<0&&pthread_cond_timedwait(&cv,&mu,&w)){printf("sin buffers a los %d\n",i);break;}}if(q>=0)libre[q]=0;pthread_mutex_unlock(&mu);if(q<0)break;
  sbuf o[2]={{&p,&hb[q],0,-1,-1},{&j,&hb[8],0,-1,-1}};request rq={i,foto?sj:sp,0,foto?2:1,o};if(foto)t0=ms();r=d->o->req(d,&rq);if(r){printf("pedir %d = %d\n",i,r);break;}}
 for(int i=0;i<60&&!fotolista;i++)usleep(100000);printf("vistas %d foto %d\n",nprev,fotolista);
 for(int q=0;q<9;q+=8){void*x=0;int rect[4]={0,0,q?mj:1280,q?1:720};r=F(18,gd,hb[q],(uint64_t)0,(uint64_t)3,rect,&x,-1);printf("lock %d %p\n",r,x);if(!x)continue;int tam=q?0:1280*720*3/2;if(q){for(int u=mj;u>mj-64;u-=1){uint16_t*z=(uint16_t*)((char*)x+u-8);if(*z==0xff){tam=*(uint32_t*)((char*)z+4);break;}}printf("JPEG %d bytes, empieza %02x%02x\n",tam,((uint8_t*)x)[0],((uint8_t*)x)[1]);}
  for(int o=0,i=0;o<tam;o+=500000,i++){char fn[60];sprintf(fn,"/tmp/pruebas/%s%d.%d",q?"foto":"vista",id,i);FILE*z=fopen(fn,"w");fwrite((char*)x+o,1,tam-o<500000?tam-o:500000,z);fclose(z);}}
 d->o->flush(d);printf("cerrar %d\n",d->c.close(d));_exit(0);}
