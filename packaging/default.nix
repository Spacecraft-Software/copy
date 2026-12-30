# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# Nix package of `copy` and `move`.
#
#   nix-build packaging            # the release below
#   nix build                      # the checked-out files, through flake.nix
{
  pkgs ? import <nixpkgs> { },
  lib ? pkgs.lib,
  rustPlatform ? pkgs.rustPlatform,
  fetchurl ? pkgs.fetchurl,
  texinfo ? pkgs.texinfo,
  src ? null,
}:

let
  version = "0.3.1";
in
rustPlatform.buildRustPackage {
  pname = "copy";
  inherit version;

  src =
    if src != null then
      src
    else
      fetchurl {
        url = "https://github.com/Spacecraft-Software/copy/releases/download/copy-v${version}/copy-${version}.tar.gz";
        sha256 = "174fd356d9b55ae0cad2eba2bae2592fe44bdeb626f8aa5d7b3d71b57a4491bc";
      };

  cargoLock.lockFile = ../Cargo.lock;

  # Release test builds have no overflow checks, which the tests require.
  checkType = "debug";

  nativeBuildInputs = [ texinfo ];
  postBuild = "make info";
  postInstall = ''
    install -Dm644 target/doc-manual/copy.info -t $out/share/info
    install -Dm644 LICENSE LICENSES/MIT.txt -t $out/share/licenses/copy
  '';

  # To keep SELinux contexts, add `libselinux` to `buildInputs` and set
  # `buildFeatures = [ "selinux-support" ]`.

  meta = {
    description = "Modern, fast file copy and move tools";
    homepage = "https://github.com/Spacecraft-Software/copy";
    license = lib.licenses.gpl3Plus;
    mainProgram = "copy";
    platforms = lib.platforms.linux;
  };
}
