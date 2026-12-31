# Snip Tux task runner.
#
# Every target delegates to ./docker/run.sh so the host GTK version never
# influences a release artifact. See docker/README.md.

set shell := ["bash", "-uc"]

default:
	@just --list

# fmt + clippy + tests + asset validation
test:
	./docker/run.sh test

# rebuild the Docker image locally (only needed when docker/** changes)
image:
	./docker/run.sh image

# release build
build:
	./docker/run.sh build

# Debian package into dist/
deb:
	./docker/run.sh deb

# Debian source package + lintian into dist/
deb-src:
	./docker/run.sh deb-src

# Fedora RPM into dist/
rpm:
	./docker/run.sh rpm

# Fedora source RPM + vendor tarball into dist/
fedora-srpm:
	./docker/run.sh fedora-srpm

# release tarball into dist/
tarball:
	./docker/run.sh tarball

# GNOME X11 session in a disposable container
gnome-x11:
	./docker/gnome/run.sh

# validate the Arch PKGBUILD
pkgbuild:
	./docker/run.sh pkgbuild

# desktop entry, AppStream, man page, icon
check-assets:
	./docker/run.sh check-assets

# run the app against the host X11 socket
gui:
	./docker/run.sh gui

# toolchain and library versions inside the container
doctor:
	./docker/run.sh doctor

# interactive shell
shell:
	./docker/run.sh shell

# remove host build artifacts and the locally built image
clean:
	rm -rf .docker-target dist
	-docker image rm -f snip-tux-local:dev
