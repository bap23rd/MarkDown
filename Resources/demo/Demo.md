# Prototype demo

Plain **bold**, *italic*, ~~struck~~, `inline code` and a [link](https://example.com). Put the cursor in any of them to see the syntax.

## Extended styling

This sentence has <c red>red text</c>, <c v=#1f61a8>a custom blue</c>, <mark>a highlight</mark>, <u>an underline</u> and <ls v=4>wide letter spacing</ls> in it.

## Text around an image

<img src="logo.png" width=170 float=right>

The picture on the right is part of the document, and this paragraph wraps around it. Lines beside the picture are shorter; once the text passes its lower edge, lines return to their full width without any extra markup.

The wrapping carries on into the next paragraph as well, because the picture is taller than the first one. This is the behaviour Word has, and the part a line-based editor cannot do. A few more words make sure that this paragraph is long enough to pass under the picture and use the whole column again, which is the case worth checking.

## Table

| Feature | Status | Notes |
|:--|:-:|--:|
| Syntax reveal | **works** | per element |
| Letter spacing | `ls` | any amount |
| Wrapping | yes | a longer note that has to wrap inside its own cell because the column is narrow |

## Lists

- First item
- Second item with a line
  that continues
  1. Nested one
  2. Nested two
- [x] Finished task
- [ ] Open task

> A quote with *emphasis*.
> It continues here.

```rust
fn main() {
    println!("Hello");
}
```

---

![Small logo](logo.png)

![Missing](nowhere.png)
