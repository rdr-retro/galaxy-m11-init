// Prueba: ¿contesta el chip Bluetooth por smd3 (órdenes) y smd2 (datos)? No imprime direcciones.
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <poll.h>
#include <termios.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
static int abre(const char*n){char p[80];int a,b;snprintf(p,80,"/sys/class/tty/%s/dev",n);FILE*f=fopen(p,"r");if(!f||fscanf(f,"%d:%d",&a,&b)!=2){printf("%s: sin dispositivo\n",n);return -1;}fclose(f);
 snprintf(p,80,"/dev/bt-%s",n);unlink(p);if(mknod(p,S_IFCHR|0600,makedev(a,b)))printf("mknod %s: %s\n",n,strerror(errno));
 int fd=-1;for(int i=0;i<20&&fd<0;i++){fd=open(p,O_RDWR|O_NOCTTY|O_NONBLOCK);if(fd<0)usleep(100000);}printf("%s: abrir %s\n",n,fd<0?strerror(errno):"bien");unlink(p);
 if(fd>=0){struct termios t;if(!tcgetattr(fd,&t)){cfmakeraw(&t);tcsetattr(fd,TCSANOW,&t);}}return fd;}
static void orden(int fd,const char*q,int op,int oculto,const unsigned char*par,int n,int ms){unsigned char b[300]={op&255,op>>8,n};memcpy(b+3,par,n);int w=write(fd,b,3+n);printf("%s -> %s\n",q,w==3+n?"enviado":strerror(errno));
 struct pollfd p={fd,POLLIN,0};while(poll(&p,1,ms)>0){int r=read(fd,b,sizeof b);if(r<=0)break;printf("  respuesta %d bytes, evento %02x",r,b[0]);if(b[0]==0x0e&&r>=6){printf(" orden %02x%02x estado %02x",b[4],b[3],b[5]);if(!oculto)for(int i=6;i<r;i++)printf(" %02x",b[i]);}puts("");if(b[0]==0x0e||b[0]==0x0f)break;}}

static unsigned char vistos[2][400][6];static int cuantos[2];
static void visto(int k,const unsigned char*a){for(int i=0;i<cuantos[k];i++)if(!memcmp(vistos[k][i],a,6))return;if(cuantos[k]<400)memcpy(vistos[k][cuantos[k]++],a,6);}
static void escucha(int fd,int ms){unsigned char b[300];struct pollfd p={fd,POLLIN,0};int tope=0;while(tope++<250&&poll(&p,1,ms)>0){int r=read(fd,b,sizeof b);if(r<=0)break;
 if(b[0]==0x02||b[0]==0x22||b[0]==0x2f)visto(0,b+3);else if(b[0]==0x3e&&b[2]==2)visto(1,b+6);else if(b[0]==0x01){puts("  búsqueda clásica terminada");break;}}}
int main(){setvbuf(stdout,0,_IOLBF,0);int c=abre("smd3"),d=abre("smd2");if(c<0)return 1;usleep(300000);unsigned char m[8]={255,255,255,255,255,255,255,0x3f};
 orden(c,"reiniciar",0x0c03,0,0,0,2000);orden(c,"avisos",0x0c01,0,m,8,2000);unsigned char two[]={2};orden(c,"modo búsqueda",0x0c45,0,two,1,2000);
 unsigned char q[]={0x33,0x8b,0x9e,6,0};orden(c,"buscar",0x0401,0,q,5,1500);escucha(c,9000);
 unsigned char lp[]={0,0x60,0,0x30,0,0,0};orden(c,"LE preparar",0x200b,0,lp,7,2000);unsigned char on[]={1,1},off[]={0,0};orden(c,"LE buscar",0x200c,0,on,2,2000);
 for(int i=0;i<1;i++)escucha(c,3000);orden(c,"LE parar",0x200c,0,off,2,2000);printf("aparatos cercanos: %d clásicos, %d de bajo consumo\n",cuantos[0],cuantos[1]);orden(c,"reiniciar",0x0c03,0,0,0,2000);close(d);close(c);return 0;}
