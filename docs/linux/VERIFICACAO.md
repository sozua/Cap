# Verificação do Cap no Linux

Este documento contém um checklist completo para verificar se o Cap está funcionando corretamente no Linux.

## Dependências por Distribuição

### Ubuntu/Debian (.deb)

```bash
sudo apt install \
  libwebkit2gtk-4.1-0 \
  libgtk-3-0 \
  libpipewire-0.3-0 \
  libpulse0 \
  libgstreamer1.0-0 \
  libgstreamer-plugins-base1.0-0 \
  gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly
```

### Fedora/RHEL (.rpm)

```bash
sudo dnf install \
  webkit2gtk4.1 \
  gtk3 \
  pipewire \
  pulseaudio-libs \
  gstreamer1 \
  gstreamer1-plugins-base \
  gstreamer1-plugins-good \
  gstreamer1-plugins-bad-free \
  gstreamer1-plugins-ugly-free
```

### Arch Linux

```bash
sudo pacman -S \
  webkit2gtk-4.1 \
  gtk3 \
  pipewire \
  libpulse \
  gstreamer \
  gst-plugins-base \
  gst-plugins-good \
  gst-plugins-bad \
  gst-plugins-ugly
```

### openSUSE

```bash
sudo zypper install \
  webkit2gtk3-soup2 \
  gtk3 \
  pipewire \
  libpulse0 \
  gstreamer \
  gstreamer-plugins-base \
  gstreamer-plugins-good \
  gstreamer-plugins-bad \
  gstreamer-plugins-ugly
```

## Checklist de Verificação

### 1. Verificar Dependências Instaladas

**WebKit:**
```bash
pkg-config --modversion webkit2gtk-4.1
```

**GTK:**
```bash
pkg-config --modversion gtk+-3.0
```

**PipeWire:**
```bash
pw-cli info 0
```

**GStreamer:**
```bash
gst-inspect-1.0 --version
```

### 2. Verificar Portais XDG (Wayland)

```bash
busctl --user list | grep -E 'portal|Portal'
```

Deve mostrar:
- `org.freedesktop.portal.Desktop`
- `org.freedesktop.impl.portal.*`

### 3. Verificar Permissões de Captura

**Testar portal de screencast:**
```bash
gdbus call --session \
  --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop \
  --method org.freedesktop.DBus.Properties.Get \
  org.freedesktop.portal.ScreenCast version
```

### 4. Verificar Câmera

**Listar dispositivos de vídeo:**
```bash
ls -la /dev/video*
```

**Verificar permissões do grupo video:**
```bash
groups | grep video
```

Se não estiver no grupo video:
```bash
sudo usermod -aG video $USER
```

### 5. Verificar Áudio

**PulseAudio/PipeWire sources:**
```bash
pactl list sources short
```

**Verificar monitor de áudio do sistema:**
```bash
pactl list sources | grep -A 2 "monitor"
```

## Testes Funcionais

### Teste 1: Captura de Tela (Wayland)

1. Abrir o Cap
2. Selecionar uma janela ou tela para capturar
3. Verificar se o portal XDG é invocado
4. Confirmar permissão no diálogo do sistema
5. Iniciar gravação por 5 segundos
6. Parar e verificar o vídeo gerado

### Teste 2: Captura de Tela (X11)

1. Executar o Cap com `GDK_BACKEND=x11`
2. Selecionar uma janela ou tela
3. Iniciar gravação por 5 segundos
4. Parar e verificar o vídeo gerado

### Teste 3: Captura de Câmera

1. Abrir o Cap
2. Ativar a câmera nas configurações
3. Verificar se a câmera aparece no preview
4. Iniciar gravação com câmera
5. Verificar se o vídeo contém a câmera

### Teste 4: Captura de Áudio

1. Iniciar reprodução de áudio no sistema
2. Abrir o Cap
3. Selecionar fonte de áudio do sistema
4. Gravar por 10 segundos
5. Verificar se o áudio está presente no vídeo

### Teste 5: Multi-Monitor

1. Conectar múltiplos monitores
2. Abrir o Cap
3. Verificar se todos os monitores são listados
4. Gravar cada monitor individualmente
5. Verificar resolução e posicionamento corretos

### Teste 6: Iniciar/Parar/Retomar

1. Iniciar gravação
2. Pausar após 5 segundos
3. Retomar gravação
4. Parar após mais 5 segundos
5. Verificar se o vídeo contém ambos os segmentos

## Diagnóstico de Problemas

### Problema: Tela preta na gravação

**Possíveis causas:**
- Portal XDG não configurado corretamente
- Driver de GPU não compatível
- Codec de vídeo não disponível

**Soluções:**
```bash
XDG_SESSION_TYPE=wayland cap
```

### Problema: Sem áudio na gravação

**Verificar fontes de áudio:**
```bash
pactl list sources
```

**Verificar se PipeWire está rodando:**
```bash
systemctl --user status pipewire
```

### Problema: Câmera não detectada

**Verificar dispositivos V4L2:**
```bash
v4l2-ctl --list-devices
```

**Verificar permissões:**
```bash
ls -la /dev/video0
```

### Problema: Crash ao iniciar

**Verificar logs:**
```bash
RUST_BACKTRACE=1 cap 2>&1 | tee cap-debug.log
```

**Verificar bibliotecas ausentes:**
```bash
ldd $(which cap) | grep "not found"
```

## Logs e Depuração

### Ativar logs detalhados

```bash
RUST_LOG=debug cap
```

### Logs do PipeWire

```bash
journalctl --user -u pipewire -f
```

### Logs do portal XDG

```bash
journalctl --user -u xdg-desktop-portal -f
```

## Variáveis de Ambiente Úteis

| Variável | Descrição |
|----------|-----------|
| `RUST_LOG=debug` | Logs detalhados do Rust |
| `GDK_BACKEND=x11` | Forçar backend X11 |
| `GDK_BACKEND=wayland` | Forçar backend Wayland |
| `PIPEWIRE_DEBUG=3` | Logs detalhados do PipeWire |
| `GST_DEBUG=3` | Logs detalhados do GStreamer |
