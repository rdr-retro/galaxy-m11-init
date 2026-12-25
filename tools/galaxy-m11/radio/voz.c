/* Escucha llamadas (QMI voz, servicio 9). No contesta, no cuelga y no imprime números. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <unistd.h>
#include <poll.h>
#include <time.h>
#include <sys/socket.h>
#include <sys/ioctl.h>
struct ad{uint16_t fam,p;uint8_t kind,q[3];uint32_t a,b,r;};
struct L{uint32_t s,i;int room,found;uint32_t mask,v[16][4];};
static double t0;static double ya(){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec+t.tv_nsec/1e9;}
static const char*E[]={"?","saliendo","ENTRANTE","hablando","preparando","sonando allí","retenida","en espera","colgando","terminada","iniciando"};
int main(int c,char**v){setvbuf(stdout,0,_IONBF,0);t0=ya();int seg=c>1?atoi(v[1]):5,s=socket(27,SOCK_DGRAM,0);struct L q={.s=9,.room=16};
 if(ioctl(s,0xc014c302,&q)<0||q.found<1){puts("no hay servicio de voz");return 1;}struct ad to={.fam=27,.kind=2,.a=q.v[0][0],.b=q.v[0][1]};
 uint8_t reg[]={0,1,0,3,0,4,0,0x12,1,0,1},info[]={0,2,0,0x2f,0,0,0};sendto(s,reg,sizeof reg,0,(void*)&to,sizeof to);
 static uint8_t r[8192];char antes[256]="";double sig=0;
 while(ya()-t0<seg){if(ya()>sig){sig=ya()+2;sendto(s,info,7,0,(void*)&to,sizeof to);}struct pollfd p={s,POLLIN};if(poll(&p,1,500)<1)continue;int z=recv(s,r,sizeof r,0);if(z<7)continue;int id=r[3]|r[4]<<8;
  if(r[0]==4&&id!=0x2e){printf("%5.1f aviso 0x%02x (%d bytes)\n",ya()-t0,id,z);continue;}
  if(id==3){printf("%5.1f registro: resultado %d\n",ya()-t0,z>10?r[10]:-1);continue;}
  for(int i=7;i+3<=z;){int k=r[i],l=r[i+1]|r[i+2]<<8;uint8_t*d=r+i+3;if(i+3+l>z)break;i+=3+l;
   if(k==2&&(d[0]||d[2])&&d[2]!=0x4a){printf("%5.1f 0x%02x error %d\n",ya()-t0,id,d[2]);}
   if(!((id==0x2e&&r[0]==4&&k==1)||(id==0x2f&&k==0x10))||l<1)continue;
   char o[256]="";int n=0;for(int j=0;j<d[0]&&1+7*(j+1)<=l&&n<180;j++){uint8_t*x=d+1+7*j;n+=snprintf(o+n,sizeof o-n,"llamada %d %s tipo %d dir %d red %d; ",x[0],x[1]<11?E[x[1]]:"?",x[2],x[3],x[4]);}
   if(strcmp(o,antes)){printf("%5.1f %s %s\n",ya()-t0,r[0]==4?"aviso":"consulta",*o?o:"ninguna");strcpy(antes,o);}}}
 puts("fin");return 0;}
