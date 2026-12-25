// Primer encendido del módem. Particiones SOLO LECTURA: lo que escribe se queda en RAM.
// No imprime IMEI, IMSI, ICCID ni números: solo estados.
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <stdint.h>
#include <unistd.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <time.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#define W "/data/android2rust/mdm"
struct ad{uint16_t fam;uint8_t type,pad0[1];uint32_t kind;uint32_t a,b;uint32_t res;}; // family@0 addrtype@4 union@8 reserved@16
_Static_assert(sizeof(struct ad)==20,"dirección");
struct args{uint32_t service,instance;int in_array,found;uint32_t mask;struct{uint32_t node,port,service,instance;}s[64];};
static double t0;static double ahora(){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec+t.tv_nsec/1e9;}
#define DI(...) do{printf("[%5.1f] ",ahora()-t0);printf(__VA_ARGS__);puts("");}while(0)
static int nodo(const char*sys,const char*out,int tipo){int a,b;FILE*f=fopen(sys,"r");if(!f||fscanf(f,"%d:%d",&a,&b)!=2){DI("falta %s",sys);return -1;}fclose(f);unlink(out);return mknod(out,tipo|0600,makedev(a,b));}
static struct disco{const char*ruta,*parte;uint8_t*ram;size_t n;int lee,esc;}D[]={{"/boot/modem_fs1","mmcblk0p46"},{"/boot/modem_fs2","mmcblk0p47"},{"/boot/modem_fsg","mmcblk0p40"},{"/boot/modem_fsc","mmcblk0p33"}};
static volatile uint32_t*mem;static uint64_t base;static uint32_t largo;
static int carga(){for(int i=0;i<4;i++){char p[100];snprintf(p,100,"/sys/class/block/%s/dev",D[i].parte);if(nodo(p,W "/p",S_IFBLK))return -1;int f=open(W "/p",O_RDONLY|O_CLOEXEC);unlink(W "/p");if(f<0){DI("%s: %s",D[i].parte,strerror(errno));return -1;}
  D[i].n=lseek(f,0,SEEK_END);lseek(f,0,SEEK_SET);D[i].ram=malloc(D[i].n);size_t k=0;while(k<D[i].n){ssize_t r=read(f,D[i].ram+k,D[i].n-k);if(r<=0)return -1;k+=r;}close(f);}return 0;}
static int tlv(uint8_t*m,int n,int t,uint8_t**v){for(int i=7;i+3<=n;){int l=m[i+1]|m[i+2]<<8;if(i+3+l>n)break;if(m[i]==t){*v=m+i+3;return l;}i+=3+l;}return -1;}
static uint32_t u32(const uint8_t*p){uint32_t v;memcpy(&v,p,4);return v;}
static void*sirve(void*x){int s=*(int*)x;static uint8_t m[8192],r[256];for(;;){struct ad de;socklen_t l=sizeof de;int n=recvfrom(s,m,sizeof m,0,(void*)&de,&l);if(n<0){if(errno==EINTR)continue;DI("disco: %s",strerror(errno));return 0;}if(n<7||m[0]!=0)continue;
  int id=m[3]|m[4]<<8,err=0,k=7;uint8_t*v;int extra=0;uint8_t ev[8];
  if(id==1){char ruta[80]={0};int q=tlv(m,n,1,&v);if(q>0&&q<80)memcpy(ruta,v,q);int i;for(i=0;i<4&&strcmp(ruta,D[i].ruta);i++);DI("disco: abre %s%s",ruta,i<4?"":" (desconocido)");if(i<4){uint32_t c=i+1;memcpy(ev,&c,4);extra=4;}else err=1;}
  else if(id==3){uint32_t c=tlv(m,n,1,&v)==4?u32(v):0;int esc=tlv(m,n,2,&v)==1?*v:-1,q=tlv(m,n,3,&v);if(c<1||c>4||esc<0||q<1)err=1;else{struct disco*d=&D[c-1];for(int i=0;i<v[0]&&!err;i++){uint8_t*e=v+1+12*i;if(1+12*(i+1)>q){err=1;break;}uint64_t sec=u32(e),of=u32(e+4),cu=u32(e+8);if(of>=base)of-=base;if((sec+cu)*512>d->n||of+cu*512>largo||of&3){DI("disco: petición fuera de sitio");err=1;break;}
     uint32_t*ram=(uint32_t*)(d->ram+sec*512);volatile uint32_t*z=mem+of/4;for(uint32_t w=0;w<cu*128;w++)if(esc)ram[w]=z[w];else z[w]=ram[w];__sync_synchronize();if(esc)d->esc+=cu;else d->lee+=cu;}}}
  else if(id==4){uint32_t q=tlv(m,n,2,&v)==4?u32(v):0;if(q>largo)err=1;else{memcpy(ev,&base,8);extra=8;}DI("disco: pide %u KB",q/1024);}
  else if(id==5){ev[0]=0;extra=1;}else if(id!=2){DI("disco: mensaje %d",id);err=1;}
  r[0]=2;r[1]=m[1];r[2]=m[2];r[3]=m[3];r[4]=m[4];r[k++]=2;r[k++]=4;r[k++]=0;r[k++]=err?1:0;r[k++]=0;r[k++]=err?3:0;r[k++]=0;if(extra){r[k++]=0x10;r[k++]=extra;r[k++]=0;memcpy(r+k,ev,extra);k+=extra;}r[5]=k-7;r[6]=0;
  if(sendto(s,r,k,0,(void*)&de,sizeof de)<0)DI("disco: respuesta %s",strerror(errno));}}
// El bus no deja enviar hasta que alguien entrega sus reglas de permisos (irsc_util en Android). Sin reglas propias valen las de fábrica: solo root.
static void reglas(){struct{int n;uint32_t s,i;unsigned r;}q={0};int s=socket(27,SOCK_DGRAM,0);int e=ioctl(s,_IOC(2,0xC3,5,16),&q);DI("reglas del bus: %d %s",e,e?strerror(errno):"");close(s);}
static volatile int listo;static int sub=-1;
static void*enciende(void*x){sub=open(W "/subsys",O_RDONLY|O_CLOEXEC);if(sub<0)DI("encender: %s",strerror(errno));else DI("encender: el módem ha arrancado");listo=sub<0?-1:1;return 0;}
static int busca(int s,uint32_t serv,uint32_t*node,uint32_t*port){struct args a;memset(&a,0,sizeof a);a.service=serv;a.in_array=64;if(ioctl(s,_IOC(3,0xC3,2,20),&a)<0)return 0;for(int i=0;i<a.found&&i<64;i++)if(a.s[i].node==3||a.s[i].node==0){*node=a.s[i].node;*port=a.s[i].port;return 1;}if(a.found>0){*node=a.s[0].node;*port=a.s[0].port;return 1;}return 0;}
static int manda(uint32_t serv,int id,const uint8_t*tl,int tn,uint8_t*r,int max){int s=socket(27,SOCK_DGRAM,0);struct ad to={.fam=27,.kind=2};uint32_t n,p;if(!busca(s,serv,&n,&p)){close(s);return -2;}to.a=n;to.b=p;uint8_t q[64]={0,1,0,id&255,id>>8,tn,0};if(tn)memcpy(q+7,tl,tn);int k=-1;if(sendto(s,q,7+tn,0,(void*)&to,sizeof to)<0){DI("pedir: %s",strerror(errno));}else{struct pollfd f={s,POLLIN,0};while(poll(&f,1,4000)>0){k=recv(s,r,max,0);if(k>0&&r[0]==2)break;}}close(s);return k;}
static int pide(uint32_t serv,int id,uint8_t*r,int max){return manda(serv,id,0,0,r,max);}
static void res(const char*q,uint8_t*r,int z){uint8_t*v;if(z<0){DI("%s: sin respuesta (%d)",q,z);return;}if(tlv(r,z,2,&v)==4)DI("%s: %s, error %d",q,v[0]?"rechazado":"aceptado",v[2]|v[3]<<8);}
static void pon(const char*p,const char*v){int f=open(p,O_WRONLY);if(f<0||write(f,v,strlen(v))<0)DI("%s: %s",p,strerror(errno));if(f>=0)close(f);}
int main(){int inf=open("/data/android2rust/mdm.txt",O_WRONLY|O_CREAT|O_TRUNC,0600);if(inf>=0)dup2(inf,1);setvbuf(stdout,0,_IOLBF,0);t0=ahora();umount2(W "/m",MNT_DETACH);mkdir(W,0700);mkdir(W "/m",0700);
 reglas();sleep(3);
 if(carga()){DI("no se pueden leer las particiones");return 1;}DI("particiones copiadas a memoria, en solo lectura");
 char b[64]={0};int f=open("/sys/class/uio/uio0/maps/map0/addr",O_RDONLY);read(f,b,63);close(f);base=strtoull(b,0,16);memset(b,0,64);f=open("/sys/class/uio/uio0/maps/map0/size",O_RDONLY);read(f,b,63);close(f);largo=strtoull(b,0,16);
 nodo("/sys/class/uio/uio0/dev",W "/uio",S_IFCHR);f=open(W "/uio",O_RDWR|O_SYNC);mem=mmap(0,largo,PROT_READ|PROT_WRITE,MAP_SHARED,f,0);if(mem==MAP_FAILED){DI("memoria compartida: %s",strerror(errno));return 1;}
 int s=socket(27,SOCK_DGRAM,0);struct ad yo={.fam=27,.kind=1,.a=14,.b=1};if(bind(s,(void*)&yo,sizeof yo)){DI("servicio de disco: %s",strerror(errno));return 1;}DI("servicio de disco anunciado");
 pthread_t h;pthread_create(&h,0,sirve,&s);
 if(nodo("/sys/class/block/mmcblk0p68/dev",W "/fw",S_IFBLK)||mount(W "/fw",W "/m","vfat",MS_RDONLY|MS_NOSUID|MS_NODEV,"shortname=lower")){DI("firmware: %s",strerror(errno));return 1;}
 pon("/sys/bus/msm_subsys/devices/subsys4/restart_level","related");pon("/sys/module/firmware_class/parameters/path",W "/m/image");
 nodo("/sys/class/subsys/subsys_modem/dev",W "/subsys",S_IFCHR);DI("encendiendo…");pthread_create(&h,0,enciende,0);
 int serv=0;uint8_t r[2048];uint32_t n,p;for(int i=0;i<22;i++){sleep(1);if(listo<0)break;if(listo&&busca(s,11,&n,&p)){DI("servicio de tarjeta presente");serv=1;break;}if(i%5==4)DI("esperando (disco: leídos %d/%d/%d/%d, escritos en RAM %d/%d/%d/%d sectores)",D[0].lee,D[1].lee,D[2].lee,D[3].lee,D[0].esc,D[1].esc,D[2].esc,D[3].esc);}
 for(int k=0;serv&&k<1;k++){sleep(3);uint8_t*v;int z=pide(11,0x2f,r,sizeof r),l;if(z<0){DI("tarjeta: sin respuesta (%d)",z);continue;}l=tlv(r,z,0x10,&v);if(l<9){DI("tarjeta: respuesta sin estado");continue;}
   int nc=v[8],i=9;DI("ranuras: %d",nc);for(int c=0;c<nc&&i+6<=l;c++){DI(" ranura %d: %s",c+1,v[i]==0?"vacía":v[i]==1?"SIM presente":"error de tarjeta");int na=v[i+5];i+=6;for(int a=0;a<na&&i+7<=l;a++){int tipo=v[i],est=v[i+1],al=v[i+6];i+=7+al;if(i+7>l)break;const char*e[]={"desconocido","detectada","PIDE PIN","PIDE PUK","código de red","ilegal","ilegal","LISTA"};DI("  aplicación tipo %d: %s, intentos de PIN %d",tipo,est<8?e[est]:"?",v[i+2]);i+=7;}}
   z=pide(2,0x2d,r,sizeof r);if(z>0&&tlv(r,z,1,&v)>=1)DI(" radio: modo %d (0 encendida, 1 bajo consumo)",v[0]);}
 if(serv){uint8_t on[]={1,1,0,0},*v;int z=manda(2,0x2e,on,4,r,sizeof r),l;res("encender la radio",r,z);
  for(int k=0;k<9;k++){sleep(4);z=pide(2,0x2d,r,sizeof r);int modo=z>0&&tlv(r,z,1,&v)>=1?v[0]:-1;z=pide(3,0x24,r,sizeof r);l=z>0?tlv(r,z,1,&v):-1;const char*e[]={"sin red","REGISTRADO","buscando","denegado","desconocido"};
   if(l>=5){DI("radio modo %d, red: %s, voz %d, datos %d, tecnologías %d (primera %d: 4 GSM, 5 UMTS, 8 LTE)",modo,v[0]<5?e[v[0]]:"?",v[1],v[2],v[4],v[4]?v[5]:0);l=tlv(r,z,0x12,&v);DI("  operador: %s",l>5&&v[4]?"con nombre":"sin nombre");}else{DI("radio modo %d",modo);res("  red",r,z);}
   z=pide(3,0x4f,r,sizeof r);if(z>0){if(tlv(r,z,0x14,&v)>=6)DI("  señal LTE: rssi %d dBm, rsrp %d dBm",(int8_t)v[0],(int16_t)(v[2]|v[3]<<8));if(tlv(r,z,0x13,&v)>=1)DI("  señal UMTS: %d dBm",(int8_t)v[0]);if(tlv(r,z,0x12,&v)>=1)DI("  señal GSM: %d dBm",(int8_t)v[0]);}}}
 DI("disco: leídos %d/%d/%d/%d, escritos solo en RAM %d/%d/%d/%d sectores",D[0].lee,D[1].lee,D[2].lee,D[3].lee,D[0].esc,D[1].esc,D[2].esc,D[3].esc);
 DI("apagando el módem");if(sub>=0)close(sub);DI("apagado");pon("/sys/module/firmware_class/parameters/path","\n");umount2(W "/m",MNT_DETACH);unlink(W "/fw");unlink(W "/uio");unlink(W "/subsys");rmdir(W "/m");rmdir(W);DI("módem apagado y todo recogido");return 0;}
