use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use markup_fmt::{Language, format_text};
use std::hint::black_box;

static HTML: &str = r##"<!DOCTYPE html>
<html lang="zh-CN">
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <link rel="preconnect" href="https://cdn.jsdelivr.net">
    <link rel="preconnect" href="https://fonts.googleapis.com">
    <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
    <link
      href="https://fonts.googleapis.com/css2?family=Fira+Code&family=Fira+Sans:ital@0;1&display=swap"
      rel="stylesheet"
    >
    <link
      rel="stylesheet"
      href="https://cdn.jsdelivr.net/npm/prism-themes@1.9.0/themes/prism-one-light.min.css"
      integrity="sha256-pheZFj4tSEB+DSck/HlBxfAuLhETo5nEPFlQ1XmOAbg="
      crossorigin
    >
    <link rel="stylesheet" href="/post.css">
    <meta name="description" content="The personal blog of Pig Fang.">
    <meta name="keywords" content="Pig Fang, GPlane, g-plane, Rust">
    <title>wat formatter 性能优化 | Pig Fang</title>
    <link rel="shortcut icon" href="/images/favicon.webp">
    <link rel="alternate" href="/atom.xml" title="Pig Fang" type="application/atom+xml">
    <link rel="alternate" href="/rss.xml" title="Pig Fang" type="application/rss+xml">
    <style>
      * {
        margin: 0;
        padding: 0;
      }
    </style>
  </head>
  <body>
    <header class="site-header">
      <a class="site-name" href="/">Pig Fang</a><nav class="site-nav">
        <a class="site-nav-item" target="_blank" rel="noopener" href="https://github.com/g-plane">GitHub</a> <a
          class="site-nav-item"
          href="/about"
        >About Me</a> <a class="site-nav-item" href="/friends.html">Friends</a>
      </nav>
    </header>
    <main>
      <h1 class="post-title">wat formatter 性能优化</h1>
      <div class="post-info">
        <span>2026/05/29</span><ul class="tags"><li class="tag"><a href="/tags/Rust/">#Rust</a></li></ul>
      </div>
      <article>
        <h2 id="使用-arena"><a class="header-anchor" href="#使用-arena">¶</a>使用 arena</h2>
        <p>
          arena 允许我们在一段连续的内存空间中分配对象，并且在 arena
          销毁时一次性释放所有对象而不是像传统的那样在离开当前作用域时就释放。这样做有两个好处：
        </p>
        <ul>
          <li>该内存空间是连续的，对 CPU 缓存友好，访问速度更快；</li>
          <li>arena 中的对象不需要单独释放，避免了频繁的 <code>drop_in_place</code> 调用。</li>
        </ul>
        <p>
          我使用的是 <a target="_blank" rel="noopener" href="https://crates.io/crates/bumpalo"
          >bumpalo</a>，它提供了能在它的 arena 中（即 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/bumpalo/latest/bumpalo/struct.Bump.html"
          ><code>Bump</code></a>）分配的 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/bumpalo/latest/bumpalo/collections/vec/struct.Vec.html"
          ><code>Vec</code></a> 类型。我就用这个 <code>Vec</code> 来替换到 wat formatter 中所有之前使用标准库 <code
          >Vec</code> 的地方。但是 tiny_pretty 只认标准库的 <code>Vec</code>，而我为了保持通用性不想让 tiny_pretty 依赖
          bumpalo，所以我给 tiny_pretty 增加了 <code>Doc::slice</code>（具体见下文）使其能接受 <code
          >&amp;[Doc]</code>，这样当我构建好 <code>bumpalo::collections::Vec&lt;Doc&gt;</code> 后调用 <code
          >.into_bump_slice()</code> 就能得到 <code>&amp;[Doc]</code>。
        </p>
        <p>
          由于 tiny_pretty 的 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.append"
          ><code>Doc::append</code></a>、<a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.concat"
          ><code>Doc::concat</code></a> 和 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.list"
          ><code>Doc::list</code></a> 方法都会在内部创建（标准库的） <code>Vec</code>，所以我配置了 Clippy
          来禁止调用这些方法。
        </p>
        <h2 id="复用同一个-Vec"><a class="header-anchor" href="#复用同一个-Vec">¶</a>复用同一个 <code>Vec</code></h2>
        <p>
          尽管使用 bumpalo 的 <code>Vec</code> 可以获得比使用标准库更高的性能，但每次创建新的 <code>Vec</code>
          还是有一定性能开销的；（因为每次都要重新分配内存空间）如果能复用同一个 <code
          >Vec</code>，在前面的使用中可能经过扩容，后面使用时如果容量足够就不需要再分配了。在优化前，wat formatter
          内输出每个 node 或 token 所带的 trivias（即空白、注释等）时都会返回一个新的 <code
          >Vec</code>；优化后，改为同一个父节点内的子 node 和 token 共用同一个专门收集 trivias 的 <code
          >Vec</code>，并让处理 trivias 的函数接收这个 <code>Vec</code> 作为参数，而不是返回一个新的 <code>Vec</code>。
        </p>
        <p>
          类似地，在 trivias 处理函数内部也优化逻辑，不再需要使用 <code>Vec</code> 来收集需要输出的 trivia
          tokens，改为一次循环迭代中直接处理并输出。（顺便减少了循环次数，也算是优化性能）
        </p>
        <h2 id="减少-Doc-group-的使用">
          <a class="header-anchor" href="#减少-Doc-group-的使用">¶</a>减少 <code>Doc::group</code> 的使用
        </h2>
        <p>
          <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.group"
          ><code>Doc::group</code></a> 是 tiny_pretty 中的一个 API：它会尝试将 group
          内的内容放在同一行，如果放不下就换行。之前 wat formatter 在很多地方使用了 <code
          >Doc::group</code>，但其实大部分是不需要的。所以我检查了整个 wat formatter 的格式化逻辑，删除了大部分的 <code
          >Doc::group</code> 调用，减少了分析和计算从而提升性能。
        </p>
        <h2 id="优先使用-array"><a class="header-anchor" href="#优先使用-array">¶</a>优先使用 array</h2>
        <p>
          由于 tiny_pretty 增加了 <code>Doc::slice</code>，所以对于固定、已知的 Doc 可以提前以 array
          的形式定义好，使用时再取它们的 slice。这样就能避免这部分的分配。
        </p>
        <h2 id="tiny-pretty-优化"><a class="header-anchor" href="#tiny-pretty-优化">¶</a>tiny_pretty 优化</h2>
        <p>
          除了 wat formatter 自身的优化，wat formatter 所使用的 <a
            target="_blank"
            rel="noopener"
            href="https://github.com/g-plane/tiny_pretty"
          >tiny_pretty</a> 也存在优化空间。
        </p>
        <h3 id="新增-Doc-slice">
          <a class="header-anchor" href="#新增-Doc-slice">¶</a>新增 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.slice"
          ><code>Doc::slice</code></a>
        </h3>
        <p>
          tiny_pretty 已经有接收 <code>Vec&lt;Doc&gt;</code> 作为参数的 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.list"
          ><code>Doc::list</code></a>，但这个是 std 的 <code>Vec</code>，而我不想让 tiny_pretty 引入 arena，因为这会导致
          API 大改。于是我想到让 tiny_pretty 接受 <code>&amp;[Doc]</code>，这样下游开发者可以自己选择用不用 arena
          以及用什么样的 arena，达到曲线救国的效果。
        </p>
        <p>
          同时，<code>Doc::group</code> 内部的类型由 <code>Vec&lt;Doc&gt;</code> 改为 <code
          >Cow&lt;[Doc]&gt;</code>，使得它能对 <code>Doc::slice(..).group()</code> 进行特殊处理而不需要重新创建 <code
          >Vec</code>。相应地，<a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.soft_line"
          ><code>Doc::soft_line</code></a> 内部实现改为创建 slice 而不是调用 <code>vec![..]</code>。
        </p>
        <h3 id="新增-Doc-char">
          <a class="header-anchor" href="#新增-Doc-char">¶</a>新增 <a
            target="_blank"
            rel="noopener"
            href="https://docs.rs/tiny_pretty/latest/tiny_pretty/enum.Doc.html#method.char"
          ><code>Doc::char</code></a>
        </h3>
        <p>
          为只输出单个字符提供专门的 API，这样就不需要创建字符串，（即使是 <code>&amp;str</code>）而且 <code
          >String</code> 内部的 <code>.push()</code> 逻辑也比 <code>.push_str()</code>
          简单。不过这个带来的性能提升很微。
        </p>
        <h3 id="复用同一个-Vec-2">
          <a class="header-anchor" href="#复用同一个-Vec-2">¶</a>复用同一个 <code>Vec</code>
        </h3>
        <p>
          与前面类似，之前的代码中在遇到 <code>Doc::group</code> 时每次都会创建一个新的 <code>Vec</code>
          用于检测和分析（是否能一行放下）。现在改为复用同一个 <code>Vec</code>，并在每次使用前先清空它。
        </p>
        <h3 id="Doc-nest-特殊处理">
          <a class="header-anchor" href="#Doc-nest-特殊处理">¶</a><code>Doc::nest</code> 特殊处理
        </h3>
        <p>
          像 <code>Doc::list(..).nest(..)</code> 和 <code>Doc::slice(..).nest(..)</code> 等在列表后立即调用 <code
          >.nest()</code> 是常见的用法，但之前 <code>Doc::nest</code> 的实现没有针对这种用法进行特别优化，只是用 <code
          >Rc&lt;Doc&gt;</code>（后来改为 <code>Box&lt;Doc&gt;</code>）来存。现在针对 <code>Vec&lt;Doc&gt;</code> 和
          <code>&amp;[Doc]</code> 这两种类型进行特殊处理，同时依然保留 <code>Box&lt;Doc&gt;</code> 作为
          fallback，并用一个 enum 来统一这三种情况。这样可以省去额外的 <code>Rc</code> 或 <code>Box</code>
          所带来的堆分配。
        </p>
        <h3 id="避免创建临时-String">
          <a class="header-anchor" href="#避免创建临时-String">¶</a>避免创建临时 <code>String</code>
        </h3>
        <p>
          我们知道每创建 <code>String</code> 都会发生堆分配，而 <code>&amp;str</code> 的 <code>repeat</code> 方法就返回
          <code>String</code>。之前的代码中，在输出缩进所需要的空格字符时，使用的是 <code>&quot;
            &quot;.repeat(..)</code>，导致每次输出缩进都创建临时的 <code>String</code>。现在改为在循环里 <code>.push('
            ')</code>，完全避免了临时的 <code>String</code>。
        </p>
        <h3 id="其它细微的优化"><a class="header-anchor" href="#其它细微的优化">¶</a>其它细微的优化</h3>
        <ul>
          <li>
            在 <code>Doc::group</code> 检测是否能一行放下时，之前的实现是将 group 内的内容通过 <code
            >.iter().map()</code> 附加一些信息后收集到 <code>Vec</code> 中再分析。现在改为接受这个
            iterator，因为在检测过程中函数有可能提前返回，这样就不需要全部复制。
          </li>
          <li>
            <code>Doc::line_or_nil</code> 和 <code>Doc::line_or_space</code> 都会返回 <code>Doc::Break</code> 这个内部
            enum variant，里面有一个 usize 记录「如果能一行放下就输出多少个空格」。由于目前只有 <code>line_or_nil</code>
            和 <code>line_or_space</code> 这两种操作，即 usize 只有 0 和 1 两种可能，所以改为直接用 bool。
          </li>
        </ul>
        <h2 id="结果"><a class="header-anchor" href="#结果">¶</a>结果</h2>
        <p>下面是在操作系统为 Linux 7.0、CPU 为 Intel i7-12700K 上的 benchmark 结果：</p>
        <table>
          <thead>
            <tr>
              <th>优化前 (µs)</th>
              <th>优化后 (µs)</th>
              <th>绝对差 (µs)</th>
              <th>相对变化</th>
              <th>性能提升倍数</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>23.493</td>
              <td>7.0656</td>
              <td>-16.4274</td>
              <td>↓ 69.92%</td>
              <td>3.32×</td>
            </tr>
          </tbody>
        </table>
        <p>下面是在 M4 Mac mini 上的 benchmark 结果，有趣的是 VS Code 内置终端似乎会拖慢在其中运行的程序：</p>
        <table>
          <thead>
            <tr>
              <th>终端</th>
              <th>优化前 (µs)</th>
              <th>优化后 (µs)</th>
              <th>绝对差 (µs)</th>
              <th>相对变化</th>
              <th>性能提升倍数</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>VS Code 内置终端</td>
              <td>34.420</td>
              <td>6.2121</td>
              <td>-28.2079</td>
              <td>↓ 81.9%</td>
              <td>5.54×</td>
            </tr>
            <tr>
              <td>Kitty</td>
              <td>20.729</td>
              <td>6.0717</td>
              <td>-14.6573</td>
              <td>↓ 70.7%</td>
              <td>3.41×</td>
            </tr>
          </tbody>
        </table>
        <p>
          对比 macOS 在 Kitty 的 benchmark 结果和 Linux 上（同样用 Kitty）的 benchmark 结果，可以确定这次优化是稳定的。
        </p>
        <p>
          不过话说回来，<a target="_blank" rel="noopener" href="https://github.com/g-plane/wasm-language-tools"
          >wasm-language-tools</a> 本来就没什么人用，用 formatter 的人可能更少，所以花这么大精力去优化完全是自嗨罢了。
        </p>
      </article>
    </main>
    <footer class="site-footer"><div>2016-2026 © Pig Fang</div></footer>
  </body>
</html>
"##;

fn bench_fmt(c: &mut Criterion) {
    let mut group = c.benchmark_group("fmt");
    group.throughput(Throughput::Bytes(HTML.len() as u64));
    group.bench_function("html", |b| {
        b.iter(|| {
            black_box(format_text(
                HTML,
                Language::Html,
                &Default::default(),
                &Default::default(),
                |code, _| Ok(code.into()),
            ))
        });
    });
}

criterion_group!(benches, bench_fmt);
criterion_main!(benches);
