;;; SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
;;; SPDX-License-Identifier: GPL-3.0-or-later

;;; GNU Guix package of `copy` and `move`.
;;;
;;;   guix build -f packaging/guix.scm
;;;   guix package -f packaging/guix.scm
;;;
;;; It needs a Guix with Rust 1.88 or newer.

(use-modules (guix build-system cargo)
             (guix download)
             (guix gexp)
             (guix packages)
             (gnu packages texinfo)
             ((guix licenses) #:prefix license:))

;; The crates of Cargo.lock. When it changes, take the new checksums from
;; `guix import crate -f Cargo.lock copy`; packaging/check.sh compares the two.
(define %crates
  (list
   (crate-source "aho-corasick" "1.1.4"
    "00a32wb2h07im3skkikc495jvncf62jl6s96vwc7bhi70h9imlyx")
   (crate-source "anstream" "0.6.21"
    "0jjgixms4qjj58dzr846h2s29p8w7ynwr9b9x6246m1pwy0v5ma3")
   (crate-source "anstyle" "1.0.13"
    "0y2ynjqajpny6q0amvfzzgw0gfw3l47z85km4gvx87vg02lcr4ji")
   (crate-source "anstyle-parse" "0.2.7"
    "1hhmkkfr95d462b3zf6yl2vfzdqfy5726ya572wwg8ha9y148xjf")
   (crate-source "anstyle-query" "1.1.5"
    "1p6shfpnbghs6jsa0vnqd8bb8gd7pjd0jr7w0j8jikakzmr8zi20")
   (crate-source "anstyle-wincon" "3.0.11"
    "0zblannm70sk3xny337mz7c6d8q8i24vhbqi42ld8v7q1wjnl7i9")
   (crate-source "assert_cmd" "2.1.1"
    "11dz6ljl8v9alh6mcbhdp0niibgxraxhibs24i1y1a8aacj6kfxw")
   (crate-source "assert_fs" "1.1.3"
    "1a97vn1dcr2szr7552dqzhnfdbdrg30abrz5zvy8cs2i3z5zclm6")
   (crate-source "autocfg" "1.5.0"
    "1s77f98id9l4af4alklmzq46f21c980v13z2r1pcxx6bqgw0d1n0")
   (crate-source "bindgen" "0.72.1"
    "15bq73y3wd3x3vxh3z3g72hy08zs8rxg1f0i1xsrrd6g16spcdwr")
   (crate-source "bitflags" "2.13.3"
    "19l6d9rh3m1n1a7b1ipy16ja7y1k55c93pgnxcrylvvkrjdncniv")
   (crate-source "bstr" "1.12.1"
    "1arc1v7h5l86vd6z76z3xykjzldqd5icldn7j9d3p7z6x0d4w133")
   (crate-source "bumpalo" "3.19.0"
    "0hsdndvcpqbjb85ghrhska2qxvp9i75q2vb70hma9fxqawdy9ia6")
   (crate-source "cc" "1.2.53"
    "0cjrx2nzlz8l93p4sfymjgsv0jicvfphd6hyhk5gyxbi2z72ypbm")
   (crate-source "cexpr" "0.6.0"
    "0rl77bwhs5p979ih4r0202cn5jrfsrbgrksp40lkfz5vk1x3ib3g")
   (crate-source "cfg-if" "1.0.4"
    "008q28ajc546z5p2hcwdnckmg0hia7rnx52fni04bwqkzyrghc4k")
   (crate-source "cfg_aliases" "0.2.1"
    "092pxdc1dbgjb6qvh83gk56rkic2n2ybm4yvy76cgynmzi3zwfk1")
   (crate-source "clang-sys" "1.8.1"
    "1x1r9yqss76z8xwpdanw313ss6fniwc1r7dzb5ycjn0ph53kj0hb")
   (crate-source "clap" "4.5.53"
    "1y035lyy5w2xx83q4c3jiy75928ldm1x2bi8ylslkgx12bh41qy9")
   (crate-source "clap_builder" "4.5.53"
    "004xasw24a9vvzpiymjkm4khffpyzqwskz7ps8gr1351x89mssyp")
   (crate-source "clap_derive" "4.5.49"
    "0wbngw649138v3jwx8pm5x9sq0qsml3sh0sfzyrdxcpamy3m82ra")
   (crate-source "clap_lex" "0.7.6"
    "13cxw9m2rqvplgazgkq2awms0rgf34myc19bz6gywfngi762imx1")
   (crate-source "colorchoice" "1.0.4"
    "0x8ymkz1xr77rcj1cfanhf416pc4v681gmkc9dzb3jqja7f62nxh")
   (crate-source "console" "0.16.1"
    "1x4x6vfi1s55nbr4i77b9r87s213h46lq396sij9fkmidqx78c5l")
   (crate-source "crossbeam-deque" "0.8.6"
    "0l9f1saqp1gn5qy0rxvkmz4m6n7fc0b3dbm6q1r5pmgpnyvi3lcx")
   (crate-source "crossbeam-epoch" "0.9.21"
    "17bdp2linl0milbmx00s3bda3fphgc85im1gqwa3p6hhhw39hx6w")
   (crate-source "crossbeam-utils" "0.8.21"
    "0a3aa2bmc8q35fb67432w16wvi54sfmb69rk9h5bhd18vw0c99fh")
   (crate-source "difflib" "0.4.0"
    "1s7byq4d7jgf2hcp2lcqxi2piqwl8xqlharfbi8kf90n8csy7131")
   (crate-source "dirs" "6.0.0"
    "0knfikii29761g22pwfrb8d0nqpbgw77sni9h2224haisyaams63")
   (crate-source "dirs-sys" "0.5.0"
    "1aqzpgq6ampza6v012gm2dppx9k35cdycbj54808ksbys9k366p0")
   (crate-source "doc-comment" "0.3.4"
    "1j8jbrw8335hciwn3h2idkfc3kmx3pfn0sxcwjw1m8lmn6w5a2bq")
   (crate-source "dunce" "1.0.5"
    "04y8wwv3vvcqaqmqzssi6k0ii9gs6fpz96j5w9nky2ccsl23axwj")
   (crate-source "either" "1.15.0"
    "069p1fknsmzn9llaizh77kip0pqmcwpdsykv2x30xpjyija5gis8")
   (crate-source "encode_unicode" "1.0.0"
    "1h5j7j7byi289by63s3w4a8b3g6l5ccdrws7a67nn07vdxj77ail")
   (crate-source "equivalent" "1.0.2"
    "03swzqznragy8n0x31lqc78g2af054jwivp7lkrbrc0khz74lyl7")
   (crate-source "errno" "0.3.15"
    "0xj7g0gdrgylxchyzxpfvvb5322j87zbhgal3pjr1fyfyiw6wpg3")
   (crate-source "fastrand" "2.3.0"
    "1ghiahsw1jd68df895cy5h3gzwk30hndidn3b682zmshpgmrx41p")
   (crate-source "filetime" "0.2.26"
    "1vb3vz83saxr084wjf2032hspx7wfc5ggggnhc15i9kg3g6ha1dw")
   (crate-source "find-msvc-tools" "0.1.8"
    "1nv8hn78xphg04l6w7iq1v8lsmmqx6ripbig18qn92m9r2yb14c5")
   (crate-source "float-cmp" "0.10.0"
    "1n760i3nxd2x0zc7fkxkg3vhvdyfbvzngna006cl9s9jacaz775h")
   (crate-source "foldhash" "0.2.0"
    "1nvgylb099s11xpfm1kn2wcsql080nqmnhj1l25bp3r2b35j9kkp")
   (crate-source "getrandom" "0.2.17"
    "1l2ac6jfj9xhpjjgmcx6s1x89bbnw9x6j9258yy6xjkzpq0bqapz")
   (crate-source "getrandom" "0.3.4"
    "1zbpvpicry9lrbjmkd4msgj3ihff1q92i334chk7pzf46xffz7c9")
   (crate-source "glob" "0.3.3"
    "106jpd3syfzjfj2k70mwm0v436qbx96wig98m4q8x071yrq35hhc")
   (crate-source "globset" "0.4.22"
    "1q5fwlqmy351ji9zghv2czxagy0hnrvkn80lij9v8j0by83pl8bi")
   (crate-source "globwalk" "0.9.1"
    "0mz7bsa66p2rrgnz3l94ac4kbklh7mq8j30iizyxjy4qyvmn1xqb")
   (crate-source "hashbrown" "0.16.1"
    "004i3njw38ji3bzdp9z178ba9x3k0c1pgy8x69pj7yfppv4iq7c4")
   (crate-source "heck" "0.5.0"
    "1sjmpsdl8czyh9ywl3qcsfsq9a307dg4ni2vnlwgnzzqhc4y0113")
   (crate-source "hermit-abi" "0.5.2"
    "1744vaqkczpwncfy960j2hxrbjl1q01csm84jpd9dajbdr2yy3zw")
   (crate-source "ignore" "0.4.35"
    "0w22yg30dw8nmxdc6bpik8y2sm28y15a9l5y0akbsxjy21gps2nz")
   (crate-source "indexmap" "2.13.0"
    "05qh5c4h2hrnyypphxpwflk45syqbzvqsvvyxg43mp576w2ff53p")
   (crate-source "indicatif" "0.18.3"
    "126b1nzklazk3mc5pazvch0s6rawai9ij0bc3hdyqqxlwh9f2xck")
   (crate-source "is_terminal_polyfill" "1.70.2"
    "15anlc47sbz0jfs9q8fhwf0h3vs2w4imc030shdnq54sny5i7jx6")
   (crate-source "itertools" "0.13.0"
    "11hiy3qzl643zcigknclh446qb9zlg4dpdzfkjaa9q9fqpgyfgj1")
   (crate-source "itoa" "1.0.19"
    "1m44ca6ihrapjhlfy1vn4zj207qyhizbv0c1iwgnr6ksc575gl9v")
   (crate-source "jiff" "1.1.1"
    "1v62fx52glmbljghkjqwg3nxgwfbkzc5hbh8sjs2fm7x9ml96lwx")
   (crate-source "jiff-core" "1.1.1"
    "0b76pj63743n0rk8vm7r4xs77bya43fm32znd44jayby5bq1iydi")
   (crate-source "jiff-static" "1.1.1"
    "06w5pdblwggrf66sgbg4050b9kcps6mbfv6x00qgh5npag9l74xm")
   (crate-source "js-sys" "0.3.83"
    "1n71vpxrzclly0530lwkcsx6mg73lipam2ak3rr1ypzmqw4kfjj6")
   (crate-source "libc" "0.2.192"
    "0223jax4v8rxd5qkll78qsig4y9892z73h2ccgfrxq3pad8bxk4c")
   (crate-source "libloading" "0.8.9"
    "0mfwxwjwi2cf0plxcd685yxzavlslz7xirss3b9cbrzyk4hv1i6p")
   (crate-source "libredox" "0.1.12"
    "05h6fb2y05h74zwaafmnf7gv3bxilzp7syqlfzw524w55kh9a2rx")
   (crate-source "linux-raw-sys" "0.12.1"
    "0lwasljrqxjjfk9l2j8lyib1babh2qjlnhylqzl01nihw14nk9ij")
   (crate-source "lock_api" "0.4.14"
    "0rg9mhx7vdpajfxvdjmgmlyrn20ligzqvn8ifmaz7dc79gkrjhr2")
   (crate-source "log" "0.4.29"
    "15q8j9c8g5zpkcw0hnd6cf2z7fxqnvsjh3rw5mv5q10r83i34l2y")
   (crate-source "memchr" "2.7.6"
    "0wy29kf6pb4fbhfksjbs05jy2f32r2f3r1ga6qkmpz31k79h0azm")
   (crate-source "minimal-lexical" "0.2.1"
    "16ppc5g84aijpri4jzv14rvcnslvlpphbszc7zzp6vfkddf4qdb8")
   (crate-source "nix" "0.30.1"
    "1dixahq9hk191g0c2ydc0h1ppxj0xw536y6rl63vlnp06lx3ylkl")
   (crate-source "nom" "7.1.3"
    "0jha9901wxam390jcf5pfa0qqfrgh8li787jx2ip0yk5b8y9hwyj")
   (crate-source "normalize-line-endings" "0.3.0"
    "1gp52dfn2glz26a352zra8h04351icf0fkqzw1shkwrgh1vpz031")
   (crate-source "num-traits" "0.2.19"
    "0h984rhdkkqd4ny9cif7y2azl3xdfb7768hb9irhpsch4q3gq787")
   (crate-source "num_cpus" "1.17.0"
    "0fxjazlng4z8cgbmsvbzv411wrg7x3hyxdq8nxixgzjswyylppwi")
   (crate-source "once_cell" "1.21.3"
    "0b9x77lb9f1j6nqgf5aka4s2qj0nly176bpbrv6f9iakk5ff3xa2")
   (crate-source "once_cell_polyfill" "1.70.2"
    "1zmla628f0sk3fhjdjqzgxhalr2xrfna958s632z65bjsfv8ljrq")
   (crate-source "option-ext" "0.2.0"
    "0zbf7cx8ib99frnlanpyikm1bx8qn8x602sw1n7bg6p9x94lyx04")
   (crate-source "parking_lot" "0.12.5"
    "06jsqh9aqmc94j2rlm8gpccilqm6bskbd67zf6ypfc0f4m9p91ck")
   (crate-source "parking_lot_core" "0.9.12"
    "1hb4rggy70fwa1w9nb0svbyflzdc69h047482v2z3sx2hmcnh896")
   (crate-source "pathdiff" "0.2.3"
    "1lrqp4ip05df8dzldq6gb2c1sq2gs54gly8lcnv3rhav1qhwx56z")
   (crate-source "portable-atomic" "1.11.1"
    "10s4cx9y3jvw0idip09ar52s2kymq8rq9a668f793shn1ar6fhpq")
   (crate-source "portable-atomic-util" "0.2.8"
    "059729m166s1ccvqfyj6lv0wz5kr4qh6yb2gphf3mk5yyfvkxaqh")
   (crate-source "predicates" "3.1.3"
    "0wrm57acvagx0xmh5xffx5xspsr2kbggm698x0vks132fpjrxld5")
   (crate-source "predicates-core" "1.0.9"
    "1yjz144yn3imq2r4mh7k9h0r8wv4yyjjj57bs0zwkscz24mlczkj")
   (crate-source "predicates-tree" "1.0.12"
    "0p223d9y02ywwxs3yl68kziswz4da4vabz67jfhp7yqx71njvpbj")
   (crate-source "prettyplease" "0.2.37"
    "0azn11i1kh0byabhsgab6kqs74zyrg69xkirzgqyhz6xmjnsi727")
   (crate-source "proc-macro2" "1.0.103"
    "1s29bz20xl2qk5ffs2mbdqknaj43ri673dz86axdbf47xz25psay")
   (crate-source "quote" "1.0.42"
    "0zq6yc7dhpap669m27rb4qfbiywxfah17z6fwvfccv3ys90wqf53")
   (crate-source "r-efi" "5.3.0"
    "03sbfm3g7myvzyylff6qaxk4z6fy76yv860yy66jiswc2m6b7kb9")
   (crate-source "rayon" "1.11.0"
    "13x5fxb7rn4j2yw0cr26n7782jkc7rjzmdkg42qxk3xz0p8033rn")
   (crate-source "rayon-core" "1.13.0"
    "14dbr0sq83a6lf1rfjq5xdpk5r6zgzvmzs5j6110vlv2007qpq92")
   (crate-source "redox_syscall" "0.5.18"
    "0b9n38zsxylql36vybw18if68yc9jczxmbyzdwyhb9sifmag4azd")
   (crate-source "redox_syscall" "0.7.0"
    "09zfw2jp6hgpn5pkayv9wh01sw410566qk8zwkljm7p6i44gxws9")
   (crate-source "redox_users" "0.5.2"
    "1b17q7gf7w8b1vvl53bxna24xl983yn7bd00gfbii74bcg30irm4")
   (crate-source "reflink-copy" "0.1.28"
    "14kv7n7mx4z27yq5h9c40q024aj1cy522hjjb84pmi1r5qkyvfr3")
   (crate-source "regex" "1.12.2"
    "1m14zkg6xmkb0q5ah3y39cmggclsjdr1wpxfa4kf5wvm3wcw0fw4")
   (crate-source "regex-automata" "0.4.19"
    "0n0i8kyv1lbpvb1i6a5x7mrybaml5q8p680s19m50mzlgpq0xmj1")
   (crate-source "regex-syntax" "0.8.12"
    "1xplhpgv7827jixdkhh17y899s8irsh5hwmrrb1y9898d9p080nr")
   (crate-source "rustc-hash" "2.1.1"
    "03gz5lvd9ghcwsal022cgkq67dmimcgdjghfb5yb5d352ga06xrm")
   (crate-source "rustix" "1.1.7"
    "0l9g0w0gh6qsycbv2n86vq7bppzb1njjm7ay3fjxb2c9kihjiz3q")
   (crate-source "rustversion" "1.0.22"
    "0vfl70jhv72scd9rfqgr2n11m5i9l1acnk684m2w83w0zbqdx75k")
   (crate-source "same-file" "1.0.6"
    "00h5j1w87dmhnvbv9l8bic3y7xxsnjmssvifw2ayvgx9mb1ivz4k")
   (crate-source "scopeguard" "1.2.0"
    "0jcz9sd47zlsgcnm1hdw0664krxwb5gczlif4qngj2aif8vky54l")
   (crate-source "selinux" "0.5.3"
    "14b1idbi9r1zj3yy0jifxjax4y87nif5xhk05vq7smb1lqag2slg")
   (crate-source "selinux-sys" "0.6.15"
    "1zfng58mz8frjzqlwv64847rcb3mdi98n4d91gz1z0xl69cbmfny")
   (crate-source "serde" "1.0.228"
    "17mf4hhjxv5m90g42wmlbc61hdhlm6j9hwfkpcnd72rpgzm993ls")
   (crate-source "serde_core" "1.0.228"
    "1bb7id2xwx8izq50098s5j2sqrrvk31jbbrjqygyan6ask3qbls1")
   (crate-source "serde_derive" "1.0.228"
    "0y8xm7fvmr2kjcd029g9fijpndh8csv5m20g4bd76w8qschg4h6m")
   (crate-source "serde_json" "1.0.157"
    "1k5rgrb1glikgq6gqn0lb9zgmj6v6gc1wp5px74xyn2bhpbhgg6y")
   (crate-source "serde_spanned" "1.0.4"
    "0xkp0qdzams5sqwndbw3xrhf4c0bb5r46w2ywkp1aqsdb8ggkfzq")
   (crate-source "shlex" "1.3.0"
    "0r1y6bv26c1scpxvhg2cabimrmwgbp4p3wy6syj9n0c4s3q2znhg")
   (crate-source "signal-hook" "0.4.1"
    "0lm9lcgprm5plrqdp6jpn14n04f78pw7kph8z1k58yy30cbd0dra")
   (crate-source "signal-hook-registry" "1.4.8"
    "06vc7pmnki6lmxar3z31gkyg9cw7py5x9g7px70gy2hil75nkny4")
   (crate-source "smallvec" "1.15.1"
    "00xxdxxpgyq5vjnpljvkmy99xij5rxgh913ii1v16kzynnivgcb7")
   (crate-source "strsim" "0.11.1"
    "0kzvqlw8hxqb7y598w1s0hxlnmi84sg5vsipp3yg5na5d1rvba3x")
   (crate-source "syn" "2.0.111"
    "11rf9l6435w525vhqmnngcnwsly7x4xx369fmaqvswdbjjicj31r")
   (crate-source "syn" "3.0.12"
    "1r9s1zrfsp1fbqs2284lwyg1hn48hg194yj2pa241mickskflbmp")
   (crate-source "tempfile" "3.23.0"
    "05igl2gml6z6i2va1bv49f9f1wb3f752c2i63lvlb9s2vxxwfc9d")
   (crate-source "termtree" "0.5.1"
    "10s610ax6nb70yi7xfmwcb6d3wi9sj5isd0m63gy2pizr2zgwl4g")
   (crate-source "thiserror" "2.0.18"
    "1i7vcmw9900bvsmay7mww04ahahab7wmr8s925xc083rpjybb222")
   (crate-source "thiserror-impl" "2.0.18"
    "1mf1vrbbimj1g6dvhdgzjmn6q09yflz2b92zs1j9n3k7cxzyxi7b")
   (crate-source "toml" "0.9.11+spec-1.1.0"
    "0ikwmd5s9ndg6afxijaxjcgxw53sd9af3mmfzymf37rh92lckbzk")
   (crate-source "toml_datetime" "0.7.5+spec-1.1.0"
    "0iqkgvgsxmszpai53dbip7sf2igic39s4dby29dbqf1h9bnwzqcj")
   (crate-source "toml_parser" "1.0.6+spec-1.1.0"
    "0i5zxv5y3z9g6r3gm6ly4q0hhkahh013q4rys2fz04cf195qn6d3")
   (crate-source "toml_writer" "1.0.6+spec-1.1.0"
    "01r6x42d1p8p5kzfsi1fm4dakm3w53vi69f2ivyqpvi1xm5g25mb")
   (crate-source "unicode-ident" "1.0.22"
    "1x8xrz17vqi6qmkkcqr8cyf0an76ig7390j9cnqnk47zyv2gf4lk")
   (crate-source "unicode-width" "0.2.2"
    "0m7jjzlcccw716dy9423xxh0clys8pfpllc5smvfxrzdf66h9b5l")
   (crate-source "unit-prefix" "0.5.2"
    "18xr6yhdvlxrv51y6js9npa3qhkzc5b1z4skr5kfzn7kkd449rc1")
   (crate-source "utf8parse" "0.2.2"
    "088807qwjq46azicqwbhlmzwrbkz7l4hpw43sdkdyyk524vdxaq6")
   (crate-source "wait-timeout" "0.2.1"
    "04azqv9mnfxgvnc8j2wp362xraybakh2dy1nj22gj51rdl93pb09")
   (crate-source "walkdir" "2.5.0"
    "0jsy7a710qv8gld5957ybrnc07gavppp963gs32xk4ag8130jy99")
   (crate-source "wasi" "0.11.1+wasi-snapshot-preview1"
    "0jx49r7nbkbhyfrfyhz0bm4817yrnxgd3jiwwwfv0zl439jyrwyc")
   (crate-source "wasip2" "1.0.1+wasi-0.2.4"
    "1rsqmpspwy0zja82xx7kbkbg9fv34a4a2if3sbd76dy64a244qh5")
   (crate-source "wasm-bindgen" "0.2.106"
    "1zc0pcyv0w1dhp8r7ybmmfjsf4g18q784h0k7mv2sjm67x1ryx8d")
   (crate-source "wasm-bindgen-macro" "0.2.106"
    "1czfwzhqrkzyyhd3g58mdwb2jjk4q2pl9m1fajyfvfpq70k0vjs8")
   (crate-source "wasm-bindgen-macro-support" "0.2.106"
    "0h6ddq6cc6jf9phsdh2a3x8lpjhmkya86ihfz3fdk4jzrpamkyyf")
   (crate-source "wasm-bindgen-shared" "0.2.106"
    "1d0dh3jn77qz67n5zh0s3rvzlbjv926p0blq5bvng2v4gq2kiifb")
   (crate-source "web-time" "1.1.0"
    "1fx05yqx83dhx628wb70fyy10yjfq1jpl20qfqhdkymi13rq0ras")
   (crate-source "winapi-util" "0.1.11"
    "08hdl7mkll7pz8whg869h58c1r9y7in0w0pk8fm24qc77k0b39y2")
   (crate-source "windows" "0.62.2"
    "10457l9ihrbw8j79z2v4plyjxkf6xvb5npd0lqwmkh702gpaszsj")
   (crate-source "windows-collections" "0.3.2"
    "0436rjbkqn3j9m2v2lcmwwk0l3n2r57yvqb7fcy4m8d8y5ddkci3")
   (crate-source "windows-core" "0.62.2"
    "1swxpv1a8qvn3bkxv8cn663238h2jccq35ff3nsj61jdsca3ms5q")
   (crate-source "windows-future" "0.3.2"
    "1jq5qs2dwzf6rl60f8gr49z2mifxsrdh4y4yfdws467ya41gkmp1")
   (crate-source "windows-implement" "0.60.2"
    "1psxhmklzcf3wjs4b8qb42qb6znvc142cb5pa74rsyxm1822wgh5")
   (crate-source "windows-interface" "0.59.3"
    "0n73cwrn4247d0axrk7gjp08p34x1723483jxjxjdfkh4m56qc9z")
   (crate-source "windows-link" "0.2.1"
    "1rag186yfr3xx7piv5rg8b6im2dwcf8zldiflvb22xbzwli5507h")
   (crate-source "windows-numerics" "0.3.1"
    "09hgbg8pf89r4090yyhh9q29ppi7yyxkgmga9ascshy19a240bkf")
   (crate-source "windows-result" "0.4.1"
    "1d9yhmrmmfqh56zlj751s5wfm9a2aa7az9rd7nn5027nxa4zm0bp")
   (crate-source "windows-strings" "0.5.1"
    "14bhng9jqv4fyl7lqjz3az7vzh8pw0w4am49fsqgcz67d67x0dvq")
   (crate-source "windows-sys" "0.60.2"
    "1jrbc615ihqnhjhxplr2kw7rasrskv9wj3lr80hgfd42sbj01xgj")
   (crate-source "windows-sys" "0.61.2"
    "1z7k3y9b6b5h52kid57lvmvm05362zv1v8w0gc7xyv5xphlp44xf")
   (crate-source "windows-targets" "0.53.5"
    "1wv9j2gv3l6wj3gkw5j1kr6ymb5q6dfc42yvydjhv3mqa7szjia9")
   (crate-source "windows-threading" "0.2.1"
    "0dsvsy33vxs0153z4n39sqkzx382cjjkrd46rb3z3zfak5dvsj9r")
   (crate-source "windows_aarch64_gnullvm" "0.53.1"
    "0lqvdm510mka9w26vmga7hbkmrw9glzc90l4gya5qbxlm1pl3n59")
   (crate-source "windows_aarch64_msvc" "0.53.1"
    "01jh2adlwx043rji888b22whx4bm8alrk3khjpik5xn20kl85mxr")
   (crate-source "windows_i686_gnu" "0.53.1"
    "18wkcm82ldyg4figcsidzwbg1pqd49jpm98crfz0j7nqd6h6s3ln")
   (crate-source "windows_i686_gnullvm" "0.53.1"
    "030qaxqc4salz6l4immfb6sykc6gmhyir9wzn2w8mxj8038mjwzs")
   (crate-source "windows_i686_msvc" "0.53.1"
    "1hi6scw3mn2pbdl30ji5i4y8vvspb9b66l98kkz350pig58wfyhy")
   (crate-source "windows_x86_64_gnu" "0.53.1"
    "16d4yiysmfdlsrghndr97y57gh3kljkwhfdbcs05m1jasz6l4f4w")
   (crate-source "windows_x86_64_gnullvm" "0.53.1"
    "1qbspgv4g3q0vygkg8rnql5c6z3caqv38japiynyivh75ng1gyhg")
   (crate-source "windows_x86_64_msvc" "0.53.1"
    "0l6npq76vlq4ksn4bwsncpr8508mk0gmznm6wnhjg95d19gzzfyn")
   (crate-source "winnow" "0.7.14"
    "0a88ahjqhyn2ln1yplq2xsigm09kxqkdkkk2c2mfxkbzszln8lss")
   (crate-source "wit-bindgen" "0.46.0"
    "0ngysw50gp2wrrfxbwgp6dhw1g6sckknsn3wm7l00vaf7n48aypi")
   (crate-source "xattr" "1.6.1"
    "0ml1mb43gqasawillql6b344m0zgq8mz0isi11wj8vbg43a5mr1j")
   (crate-source "xxhash-rust" "0.8.15"
    "1lrmffpn45d967afw7f1p300rsx7ill66irrskxpcm1p41a0rlpx")
   (crate-source "zmij" "1.0.23"
    "06zwri21nnrl34rwinmvbciap8yk1mrl8qfg9pff7lgspc56sri9")))

(package
  (name "copy")
  (version "0.3.1")
  (source
   (origin
     (method url-fetch)
     (uri (string-append "https://github.com/Spacecraft-Software/copy"
                         "/releases/download/copy-v" version
                         "/copy-" version ".tar.gz"))
     (sha256
      (base32 "1g4i8ixbaw9xgdfsmy16nvg4pr1gb7ibm8pbsb5f0nmmv5bd6kqp"))))
  (build-system cargo-build-system)
  (arguments
   (list
    #:install-source? #f
    #:phases
    #~(modify-phases %standard-phases
        ;; The tests require overflow checks, which a release build leaves out.
        (add-before 'check 'turn-on-overflow-checks
          (lambda _
            (setenv "CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS" "true")))
        (add-after 'check 'turn-off-overflow-checks
          (lambda _
            (unsetenv "CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS")))
        (add-after 'install 'install-manual
          (lambda _
            (invoke "make" "info")
            (install-file "target/doc-manual/copy.info"
                          (string-append #$output "/share/info"))
            (install-file "LICENSES/MIT.txt"
                          (string-append #$output "/share/doc/copy-"
                                         #$version)))))))
  (native-inputs (list texinfo))
  (inputs %crates)
  (home-page "https://github.com/Spacecraft-Software/copy")
  (synopsis "Fast file copy and move tools that ask before they overwrite")
  (description
   "This package provides @command{copy} and @command{move}, parallel
replacements for @command{cp} and @command{mv}.  They ask before they replace a
file, can check a copy with a checksum, resume interrupted copies, and keep
sparse files, permissions and extended attributes.")
  (license license:gpl3+))
