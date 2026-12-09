<div align="center">

# Vasak Store

[![Quality Gate Status](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)
[![Lines of Code](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=ncloc)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)
[![Bugs](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=bugs)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)
[![Maintainability Rating](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=sqale_rating)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)
[![Security Rating](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=security_rating)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)
[![Reliability Rating](https://sonarcloud.io/api/project_badges/measure?project=Vasak-OS_vasak-store&metric=reliability_rating)](https://sonarcloud.io/summary/new_code?id=Vasak-OS_vasak-store)

Tienda de aplicaciones para el escritorio VasakOS.

![VasakOS](https://img.shields.io/badge/VasakOS-Desktop-6A0DAD?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Linux-1793D1?style=flat-square&logo=linux&logoColor=white)
![License](https://img.shields.io/badge/license-GPL--3.0-4CAF50?style=flat-square)
![Release](https://img.shields.io/github/v/release/Vasak-OS/vasak-store?style=flat-square&color=4CAF50)

</div>

## Resumen

Vasak Store es una aplicación de escritorio hecha con Tauri 2 y Vue 3 para buscar, instalar y administrar software en VasakOS.

Lo que hace hoy, según el código:

- Lee las bases de datos de pacman en el proceso de la ventana (con `alpm`), en un hilo propio: buscar, listar instalados y calcular actualizaciones no necesitan privilegios ni pasar por el servicio.
- Muestra una portada de descubrimiento con una selección, novedades y categorías tomadas del catálogo de AppStream (`/usr/share/swcatalog/xml`), cuando está disponible.
- Busca por nombre/resumen en los repositorios configurados; opcionalmente incluye resultados del AUR.
- Muestra fichas de paquetes con descripción, capturas, dependencias, tamaños y metadatos; para paquetes del AUR permite ver el PKGBUILD (`receta_del_aur`) antes de compilar.
- Instala, quita y actualiza paquetes a través de un servicio de sistema D-Bus (`vasak-store-daemon`), que es el único componente que modifica el sistema.
- Previsualiza operaciones antes de confirmarlas (paquetes a instalar/quitar/actualizar, conflictos, descarga y cambio de espacio).
- Permite administrar repositorios de pacman: listar, activar/desactivar, agregar y quitar (escritura delegada al servicio).
- Integra AppImage: lista AppImage encontrados, integra un `.AppImage` al directorio de datos de la app, crea una entrada de menú y permite ejecutarlo o quitarlo.
- Guarda un ajuste local (`aur` encendido/apagado) en `ajustes.json` dentro del directorio de configuración de la app.
- Usa plugins de VasakOS para configuración, iconos, i18n, menú contextual y diario del sistema (`vsk-journal`).

## Arquitectura

El repositorio es un workspace de Cargo con tres piezas:

- `protocol/` (`vasak-store-protocol`): contrato D-Bus y tipos compartidos entre la app y el servicio. También contiene validadores de nombres/rutas/servidores.
- `daemon/` (`vasak-store-daemon`): servicio de sistema que corre como root. Cambia paquetes, escribe `/etc/pacman.conf` y emite señales de progreso. No atiende consultas de catálogo/listado.
- `src-tauri/` (`vasak-store`): backend Tauri + frontend Vue. Lee pacman/AppStream/AppImage localmente y habla con el servicio por D-Bus para operaciones privilegiadas.

## Instalación

### Desde el PKGBUILD (Arch Linux)

La receta está en `Vasak-OS/PKGBUILDS` (`vasak-store/PKGBUILD`):

```bash
git clone https://github.com/Vasak-OS/PKGBUILDS.git
cd PKGBUILDS/vasak-store
makepkg -si
```

Dependencias declaradas en la receta: `webkit2gtk-4.1`, `gtk3`, `cairo`, `gdk-pixbuf2`, `glib2`, `libsoup3`, `hicolor-icon-theme`, `desktop-file-utils`, `dbus`, `polkit`, `pacman`, `archlinux-appstream-data`. Dependencias opcionales: `git` (recetas del AUR) y `base-devel` (compilar paquetes del AUR).

## Desarrollo

### Requisitos

- [Rust](https://rustup.rs/) (stable)
- [Bun](https://bun.sh/)
- Dependencias del sistema para compilar Tauri/WebKitGTK en Linux (las mismas que usa el CI): `build-essential` (en Ubuntu) y las bibliotecas de Tauri/WebKitGTK; en Arch, las del `PKGBUILD`.

### Comandos

```bash
# Instalar dependencias JS
bun install --frozen-lockfile

# Desarrollo (frontend + Tauri)
bun run dev

# Compilar frontend (vue-tsc + vite)
bun run build

# Vista previa del frontend
bun run preview

# Pruebas JS
bun test

# Lint (Biome)
bun run lint
bun run lint:fix
bun run format

# Tauri CLI
bun run tauri -- <comando>
```

## Estructura

```text
vasak-store/
├── src/                        # Frontend Vue 3
│   ├── assets/                 # Estilos globales
│   ├── components/             # UI de tienda (tarjetas, barra, diálogos)
│   ├── composables/            # Utilidades reactivas
│   ├── layouts/                # Layout de ventana
│   ├── router/                 # Rutas (hash router)
│   ├── stores/                 # Pinia (tienda, operaciones, ajustes)
│   ├── tools/                  # API invoke, formato, CSP, tema
│   └── views/                  # Descubrir, Instaladas, Actualizaciones, Repositorios, Detalle
├── src-tauri/                  # Backend Tauri (crate `vasak-store`)
│   ├── src/
│   │   ├── comandos.rs         # Comandos Tauri
│   │   ├── lector.rs           # Lectura de ALPM/AppStream (hilo propio)
│   │   ├── cliente.rs          # Cliente D-Bus del servicio
│   │   ├── catalogo.rs         # Catálogo AppStream
│   │   ├── medios.rs           # Iconos/capturas en caché
│   │   ├── aur.rs              # Búsqueda, receta y compilación AUR
│   │   ├── appimage.rs         # Integración de AppImage
│   │   ├── ajustes.rs          # Ajustes locales (aur on/off)
│   │   ├── commands/webkit.rs  # Ajuste de WebKit
│   │   └── lib.rs              # Arranque y registro de comandos
│   ├── locales/                # Traducciones (en.yml, es.yml)
│   ├── capabilities/           # Capacidades Tauri
│   └── tauri.conf.json         # Configuración de Tauri/bundle
├── protocol/                   # Crate `vasak-store-protocol` (contrato D-Bus)
├── daemon/                     # Crate `vasak-store-daemon` (servicio root)
├── packaging/                  # D-Bus, polkit, systemd, desktop
├── tests/                      # Pruebas JS (bun test)
└── .github/workflows/ci.yml    # CI compartido de VasakOS
```

## Servicio D-Bus

El servicio del sistema expone:

- Bus: sistema
- Nombre: `ar.net.vasak.os.Store`
- Ruta: `/ar/net/vasak/os/Store`
- Interfaz: `ar.net.vasak.os.Store`

Métodos (según `protocol/src/lib.rs` y `daemon/src/main.rs`): `Instalar`, `InstalarArchivos`, `Quitar`, `Actualizar`, `Sincronizar`, `Previsualizar`, `Repositorios`, `CambiarRepositorio`, `AgregarRepositorio`, `QuitarRepositorio`.

Señales: `Avance`, `Registro`, `Terminada`.

Acciones de polkit: `ar.net.vasak.os.store.gestionar-paquetes` y `ar.net.vasak.os.store.gestionar-repositorios`.

## Configuración

La aplicación guarda sus ajustes en `ajustes.json` dentro del directorio de configuración de la app (`app_config_dir`, por ejemplo `~/.config/vasak-store/` según la resolución de Tauri).

Clave actual:

- `aur` (`bool`): incluye resultados del AUR al buscar. Viene apagado por defecto.

El idioma de la interfaz se toma del entorno (`LC_ALL`, `LC_MESSAGES`, `LANG`) y cae en español si no hay uno soportado.

## Pruebas y calidad

```bash
# Pruebas JS (como en CI localmente)
bun test

# Lint
bunx --bun biome check .

# Tipos
bunx vue-tsc --noEmit

# Pruebas Rust que corre el CI
cargo fmt --check
cargo test -p vasak-store-protocol --locked
```

El CI (`.github/workflows/ci.yml`) usa el workflow compartido `Vasak-OS/.github/.github/workflows/app.yml` con `pruebas_rust: -p vasak-store-protocol` y `paquetes_rust: build-essential`. El daemon y la app Tauri no se prueban en ese job porque enlazan con `libalpm`, que no está en el runner de Ubuntu.

## Contribuir

- [Guía de contribución](https://github.com/Vasak-OS/.github/blob/main/CONTRIBUTING.md)
- [Plantillas de issues](https://github.com/Vasak-OS/.github/tree/main/.github/ISSUE_TEMPLATE)
- [Seguridad](https://github.com/Vasak-OS/.github/blob/main/SECURITY.md)
- [Avisos](https://github.com/Vasak-OS/.github/blob/main/AVISOS.md)
- Reglas del taller: [AGENTS.md](https://github.com/Vasak-OS/workspace/blob/main/AGENTS.md)

## Contribuidores

> Este bloque lo actualiza el CI; muestra quienes aportaron código a este repo.

<div align="center">
  <a href="https://github.com/JoaquinDecima" target="_blank"><img src="https://avatars.githubusercontent.com/u/11674229?v=4&s=40" width="40" height="40" alt="JoaquinDecima" style="border-radius: 50%; margin: 2px;" title="JoaquinDecima"></a>
</div>

[Ver todos los contribuidores](https://github.com/Vasak-OS/vasak-store/graphs/contributors)

## Donadores

<div align="center">
  <a href="https://github.com/sponsors/JoaquinDecima/sponsorships?tier_id=402280&preview=false" target="_blank">
    <img src="https://img.shields.io/badge/Sponsor-$1-ff69b4?style=for-the-badge&logo=github-sponsors&logoColor=white" alt="Sponsor $1" />
  </a>
  <a href="https://github.com/sponsors/JoaquinDecima/sponsorships?tier_id=402281&preview=false" target="_blank">
    <img src="https://img.shields.io/badge/Sponsor-$2-blue?style=for-the-badge&logo=github-sponsors&logoColor=white" alt="Sponsor $2" />
  </a>
  <a href="https://github.com/sponsors/JoaquinDecima/sponsorships?tier_id=402282&preview=false" target="_blank">
    <img src="https://img.shields.io/badge/Sponsor-$5-green?style=for-the-badge&logo=github-sponsors&logoColor=white" alt="Sponsor $5" />
  </a>
  <a href="https://github.com/sponsors/JoaquinDecima/sponsorships?tier_id=402283&preview=false" target="_blank">
    <img src="https://img.shields.io/badge/Sponsor-$10-orange?style=for-the-badge&logo=github-sponsors&logoColor=white" alt="Sponsor $10" />
  </a>
</div>

---

<div align="center">

Hecho con 💜 para VasakOS

</div>
