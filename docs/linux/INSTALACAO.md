# Instalação do Cap no Linux

Este documento descreve como compilar e instalar o Cap em diferentes distribuições Linux.

## Pré-requisitos Gerais

### Ferramentas de Build

- **Rust** 1.75+ (recomendado via rustup)
- **Node.js** 20.x
- **pnpm** 10.5.2
- **Git**

### Instalar Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env
```

### Instalar Node.js via nvm

```bash
curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.39.0/install.sh | bash
source ~/.bashrc
nvm install 20
nvm use 20
```

### Instalar pnpm

```bash
npm install -g pnpm@10.5.2
```

## Dependências de Build por Distribuição

### Ubuntu/Debian

```bash
sudo apt update
sudo apt install -y \
  build-essential \
  curl \
  wget \
  file \
  libssl-dev \
  libgtk-3-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libwebkit2gtk-4.1-dev \
  libpipewire-0.3-dev \
  libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev \
  libgstreamer-plugins-bad1.0-dev \
  libclang-dev \
  clang \
  cmake \
  pkg-config \
  libv4l-dev \
  libpulse-dev \
  nasm \
  yasm
```

### Fedora

```bash
sudo dnf groupinstall -y "Development Tools"
sudo dnf install -y \
  openssl-devel \
  gtk3-devel \
  libappindicator-gtk3-devel \
  librsvg2-devel \
  webkit2gtk4.1-devel \
  pipewire-devel \
  gstreamer1-devel \
  gstreamer1-plugins-base-devel \
  gstreamer1-plugins-bad-free-devel \
  clang-devel \
  clang \
  cmake \
  pkgconfig \
  libv4l-devel \
  pulseaudio-libs-devel \
  nasm \
  yasm
```

### Arch Linux

```bash
sudo pacman -S --needed \
  base-devel \
  openssl \
  gtk3 \
  libappindicator-gtk3 \
  librsvg \
  webkit2gtk-4.1 \
  pipewire \
  gstreamer \
  gst-plugins-base \
  gst-plugins-bad \
  clang \
  cmake \
  pkgconf \
  v4l-utils \
  libpulse \
  nasm \
  yasm
```

### openSUSE

```bash
sudo zypper install -y \
  -t pattern devel_basis \
  libopenssl-devel \
  gtk3-devel \
  libappindicator3-devel \
  librsvg-devel \
  webkit2gtk3-soup2-devel \
  pipewire-devel \
  gstreamer-devel \
  gstreamer-plugins-base-devel \
  gstreamer-plugins-bad-devel \
  clang-devel \
  clang \
  cmake \
  pkg-config \
  libv4l-devel \
  libpulse-devel \
  nasm \
  yasm
```

## Compilação

### Clonar o Repositório

```bash
git clone https://github.com/CapSoftware/Cap.git
cd Cap
```

### Instalar Dependências do Projeto

```bash
pnpm install
```

### Compilar em Modo Debug

```bash
pnpm run dev:desktop
```

### Compilar em Modo Release

```bash
cd apps/desktop
pnpm tauri:build
```

O binário compilado estará em:
```
apps/desktop/src-tauri/target/release/cap
```

## Instalação Manual

### Copiar Binário

```bash
sudo cp apps/desktop/src-tauri/target/release/cap /usr/local/bin/
```

### Criar Arquivo .desktop

```bash
sudo tee /usr/share/applications/cap.desktop << 'EOF'
[Desktop Entry]
Name=Cap
Comment=Screen Recording Made Simple
Exec=cap
Icon=cap
Terminal=false
Type=Application
Categories=AudioVideo;Video;Recorder;
Keywords=screen;recording;capture;video;
StartupNotify=true
EOF
```

### Instalar Ícone

```bash
sudo cp apps/desktop/src-tauri/icons/icon.png /usr/share/icons/hicolor/256x256/apps/cap.png
sudo gtk-update-icon-cache /usr/share/icons/hicolor/
```

## Distribuição Recomendada: AppImage

O AppImage é o formato recomendado para distribuição do Cap no Linux. Ele funciona em qualquer distribuição sem necessidade de instalação de dependências adicionais.

### Gerar AppImage

```bash
cd apps/desktop
pnpm tauri build --bundles appimage
```

O AppImage estará em:
```
apps/desktop/src-tauri/target/release/bundle/appimage/
```

### Executar AppImage

```bash
chmod +x Cap*.AppImage
./Cap*.AppImage
```

### Integração com o Sistema

Para integrar o AppImage ao sistema, você pode usar o [AppImageLauncher](https://github.com/TheAssassin/AppImageLauncher) ou o [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever).

---

## Pacotes Alternativos por Distribuição

### Gerar .deb (Ubuntu/Debian)

O Tauri gera automaticamente um pacote .deb:

```bash
cd apps/desktop
pnpm tauri:build
```

O pacote estará em:
```
apps/desktop/src-tauri/target/release/bundle/deb/
```

Instalar:
```bash
sudo dpkg -i apps/desktop/src-tauri/target/release/bundle/deb/*.deb
sudo apt install -f
```

### Gerar .rpm (Fedora/RHEL)

```bash
cd apps/desktop
pnpm tauri:build
```

O pacote estará em:
```
apps/desktop/src-tauri/target/release/bundle/rpm/
```

Instalar:
```bash
sudo dnf install apps/desktop/src-tauri/target/release/bundle/rpm/*.rpm
```

## Configuração Pós-Instalação

### Permissões de Câmera

Adicionar usuário ao grupo video:
```bash
sudo usermod -aG video $USER
```

Fazer logout e login para aplicar.

### Permissões de Captura de Tela (Wayland)

Em ambientes Wayland, o Cap utiliza os portais XDG para captura de tela. Certifique-se de que os portais estão instalados:

**GNOME:**
```bash
sudo apt install xdg-desktop-portal-gnome
```

**KDE:**
```bash
sudo apt install xdg-desktop-portal-kde
```

**wlroots (Sway, Hyprland):**
```bash
sudo apt install xdg-desktop-portal-wlr
```

### Verificar Instalação

```bash
cap --version
```

## Desinstalação

### Se instalado via .deb

```bash
sudo apt remove cap
```

### Se instalado via .rpm

```bash
sudo dnf remove cap
```

### Se instalado manualmente

```bash
sudo rm /usr/local/bin/cap
sudo rm /usr/share/applications/cap.desktop
sudo rm /usr/share/icons/hicolor/256x256/apps/cap.png
```

## Solução de Problemas de Compilação

### Erro: webkit2gtk-4.1 não encontrado

Verificar se a versão correta está instalada:
```bash
pkg-config --modversion webkit2gtk-4.1
```

Algumas distribuições podem ter apenas webkit2gtk-4.0. Neste caso, pode ser necessário compilar a versão 4.1 manualmente ou usar uma distribuição mais recente.

### Erro: libpipewire não encontrado

Instalar pacote de desenvolvimento:
```bash
sudo apt install libpipewire-0.3-dev
```

### Erro: clang não encontrado

```bash
sudo apt install clang libclang-dev
```

### Erro de memória durante compilação

Aumentar swap ou limitar jobs paralelos:
```bash
CARGO_BUILD_JOBS=2 pnpm tauri:build
```

### Erro: nasm/yasm não encontrado

Necessário para compilar codecs de vídeo:
```bash
sudo apt install nasm yasm
```
