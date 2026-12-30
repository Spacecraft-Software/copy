{
  description = "copy — a modern, fast, parallel file copying tool for Linux";

  inputs = {
    # nixos-unstable carries a Rust new enough for edition 2024 (rustc >= 1.85).
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    let
      # The checked-out files. The release is packaging/default.nix alone.
      package = pkgs: pkgs.callPackage ./packaging/default.nix {
        inherit pkgs;
        src = self;
      };
    in
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = import nixpkgs { inherit system; };
        copy = package pkgs;
      in
      {
        packages.default = copy;
        packages.copy = copy;

        apps.default = flake-utils.lib.mkApp {
          drv = copy;
          name = "copy";
        };

        devShells.default = pkgs.mkShell {
          inputsFrom = [ copy ];
          packages = with pkgs; [ cargo rustc clippy rustfmt rust-analyzer ];
        };
      })
    // {
      # Usable from other flakes: inputs.copy.overlays.default
      overlays.default = final: _prev: { copy = package final; };
    };
}
