/* suena ARCHIVO.pcm SALIDA(PRI|INT0|INT4) : 48 kHz estéreo s16 por el altavoz del códec */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/ioctl.h>
#include <sound/asound.h>
__asm__(".section .rodata\n.global t0\nt0: .incbin \"tono.pcm\"\n.global t1\nt1:\n.previous\n");extern const char t0[],t1[];
static int ctl;
static int pon(const char*n,const char*v){struct snd_ctl_elem_info I={0};I.id.iface=SNDRV_CTL_ELEM_IFACE_MIXER;strncpy((char*)I.id.name,n,43);if(ioctl(ctl,SNDRV_CTL_IOCTL_ELEM_INFO,&I)){printf("  no hay «%s»\n",n);return -1;}
 static struct snd_ctl_elem_value V;memset(&V,0,sizeof V);V.id=I.id;ioctl(ctl,SNDRV_CTL_IOCTL_ELEM_READ,&V);if(I.type==3){int k=0,n2=I.value.enumerated.items;for(;k<n2;k++){struct snd_ctl_elem_info J=I;J.value.enumerated.item=k;ioctl(ctl,SNDRV_CTL_IOCTL_ELEM_INFO,&J);if(!strcmp(J.value.enumerated.name,v))break;}if(k==n2){printf("  «%s» no admite %s\n",n,v);return -1;}V.value.enumerated.item[0]=k;}
 else for(int k=0;k<I.count&&k<8;k++)V.value.integer.value[k]=atoi(v);int r=ioctl(ctl,SNDRV_CTL_IOCTL_ELEM_WRITE,&V);printf("  %s=%s %s\n",n,v,r<0?strerror(errno):"ok");return r;}
static void masc(struct snd_pcm_hw_params*p,int k,int b){struct snd_mask*m=&p->masks[k];memset(m,0,sizeof*m);m->bits[b>>5]|=1u<<(b&31);}
static void inter(struct snd_pcm_hw_params*p,int k,unsigned v){struct snd_interval*i=&p->intervals[k-SNDRV_PCM_HW_PARAM_FIRST_INTERVAL];i->min=i->max=v;i->integer=1;}
int main(int c,char**v){setvbuf(stdout,0,_IONBF,0);ctl=open("/dev/snd/controlC0",O_RDWR);char m[64];snprintf(m,64,"%s_MI2S_RX Audio Mixer MultiMedia1",v[2]);
 pon(m,"1");pon("RX3 Digital Volume","84");pon("RX3 MIX1 INP1","RX1");pon("SPK","Switch");
 int f=open("/dev/snd/pcmC0D0p",O_RDWR);if(f<0){perror("pcm");return 1;}struct snd_pcm_hw_params h;memset(&h,0,sizeof h);for(int i=0;i<=2;i++)memset(&h.masks[i],0xff,sizeof h.masks[i]);for(int i=0;i<12;i++){h.intervals[i].min=0;h.intervals[i].max=~0u;}h.rmask=~0u;h.info=~0u;
 masc(&h,SNDRV_PCM_HW_PARAM_ACCESS,SNDRV_PCM_ACCESS_RW_INTERLEAVED);masc(&h,SNDRV_PCM_HW_PARAM_FORMAT,SNDRV_PCM_FORMAT_S16_LE);masc(&h,SNDRV_PCM_HW_PARAM_SUBFORMAT,0);inter(&h,SNDRV_PCM_HW_PARAM_SAMPLE_BITS,16);inter(&h,SNDRV_PCM_HW_PARAM_FRAME_BITS,32);inter(&h,SNDRV_PCM_HW_PARAM_CHANNELS,2);inter(&h,SNDRV_PCM_HW_PARAM_RATE,48000);inter(&h,SNDRV_PCM_HW_PARAM_PERIOD_SIZE,1920);inter(&h,SNDRV_PCM_HW_PARAM_PERIODS,2);
 if(ioctl(f,SNDRV_PCM_IOCTL_HW_PARAMS,&h)){perror("formato");return 1;}struct snd_pcm_sw_params s={0};s.tstamp_mode=0;s.period_step=1;s.avail_min=1;s.start_threshold=1920;s.stop_threshold=3840;s.boundary=3840;while(s.boundary*2<=0x3fffffff)s.boundary*=2;if(ioctl(f,SNDRV_PCM_IOCTL_SW_PARAMS,&s))perror("sw");
 if(ioctl(f,SNDRV_PCM_IOCTL_PREPARE)){perror("preparar");}else{FILE*a=fmemopen((void*)t0,t1-t0,"r");static short b[1920*2];int n=0,mal=0;size_t k;while(a&&(k=fread(b,4,1920,a))){struct snd_xferi x={0,b,k};if(ioctl(f,SNDRV_PCM_IOCTL_WRITEI_FRAMES,&x)){if(!mal++)perror("escribir");ioctl(f,SNDRV_PCM_IOCTL_PREPARE);if(mal>5)break;}else n+=x.result;}ioctl(f,SNDRV_PCM_IOCTL_DRAIN);printf("tocados %d ms, fallos %d\n",n/48,mal);}
 close(f);pon("SPK","ZERO");pon("RX3 MIX1 INP1","ZERO");pon(m,"0");return 0;}
