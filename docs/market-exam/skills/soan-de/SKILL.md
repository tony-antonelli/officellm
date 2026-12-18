---
name: soan-de
description: Soạn và rà đề kiểm tra, đề thi tiếng Việt, kèm ma trận, đáp án và hướng dẫn chấm.
---

# Soạn và rà đề kiểm tra, đề thi

Áp dụng khi giáo viên cần lập ma trận, soạn đề mới, chỉnh sửa đề hiện có hoặc kiểm tra đề trước khi phát. Đọc [quy trình rà đề](references/ra-de.md) khi lập hoặc rà một bộ đề hoàn chỉnh.

## Chốt yêu cầu và nguồn

- Xác định môn, lớp, phạm vi bài học, yêu cầu cần đạt, thời lượng, thang điểm, số câu, dạng câu, mức độ và quy cách trình bày. Hỏi các thông tin còn thiếu nếu chúng ảnh hưởng đến nội dung hoặc cách tính điểm.
- Đọc tài liệu giáo viên cung cấp trong dự án và các mẫu có trong `references/mau-de/` nếu phù hợp. Ghi rõ mẫu, trang hoặc mục làm căn cứ. Xác minh yêu cầu của trường và chương trình áp dụng từ nguồn giáo viên cung cấp. Nếu chưa có căn cứ, ghi rõ giả định để giáo viên xác nhận.
- Với đề cần rà, giữ nguyên bản gốc và phân biệt lỗi nội dung, lỗi đáp án, lỗi điểm, lỗi trình bày và đề xuất chỉnh sửa. Chỉ sửa khi giáo viên yêu cầu.

## Lập ma trận và đặc tả

- Dùng ma trận đã được giáo viên chốt nếu có. Nếu cần lập mới, trình ma trận gồm chủ đề, yêu cầu cần đạt, mức độ nhận thức, dạng câu, mã câu/ý, số câu và điểm. Dùng hệ mức độ, tỉ lệ và quy cách giáo viên yêu cầu.
- Kiểm tra độ phủ, số lượng câu theo từng dạng, điểm/tỉ lệ từng chủ đề và mức độ, tổng điểm, khả năng làm bài trong thời lượng. Mỗi câu hoặc ý có một mã duy nhất để đối chiếu với đề và hướng dẫn chấm.
- Chờ duyệt ma trận mới trước khi viết đề nếu giáo viên chưa yêu cầu thực hiện trọn bộ trong một lượt.

## Soạn đề và hướng dẫn chấm

- Điền thông tin đã chốt vào `thong-tin.tex`. Viết đề đầy đủ trong `cau-hoi.tex`, giữ số câu liên tục hoặc dùng đúng mã phần/câu của mẫu đã duyệt. Đặt điểm và chỉ dẫn làm bài rõ ràng.
- Viết ma trận, đặc tả khi cần, đáp án, lời giải và điểm từng ý vào `huong-dan-cham.tex`. Mỗi đáp án phải tương ứng đúng mã câu/ý và dữ kiện đề. Tự giải từng câu trước khi ghi đáp án, kể cả khi đề đã có đáp án do giáo viên cung cấp.
- Với câu trắc nghiệm một lựa chọn, bảo đảm có đúng một đáp án và các phương án nhiễu hợp lý. Với đúng/sai, rà từng mệnh đề và nêu quy tắc tính điểm. Với trả lời ngắn, quy định đơn vị, cách làm tròn hoặc đáp án tương đương khi cần. Với tự luận, chia điểm theo ý, nêu tiêu chí đạt điểm và cách chấm lời giải tương đương hoặc có sai sót trung gian.
- Nếu giáo viên yêu cầu nhiều mã đề, lập bảng đối chiếu từng mã câu, thứ tự phương án, đáp án và điểm tương ứng. Kiểm tra từng mã độc lập.
- Khi sửa câu hỏi, cập nhật ma trận, đáp án và hướng dẫn chấm trong cùng lượt. Rà lại số câu, tổng điểm từng phần, điểm từng ý và tổng toàn đề.

## Xuất và rà bản in

- Giữ `main.tex` là bản học sinh. `giao-vien.tex` dùng chung thông tin và câu hỏi rồi thêm phụ lục giáo viên. Đặt ma trận, đáp án, gợi ý và tiêu chí chấm trong `huong-dan-cham.tex`.
- OfficeLLM tự biên dịch `main.tex` để xem trước. Trong ứng dụng desktop, chọn Xuất → PDF học sinh hoặc PDF giáo viên. Khi cần kiểm tra bằng Tectonic, biên dịch riêng từ thư mục dự án bằng `tectonic -X compile giao-vien.tex --outdir build --keep-logs`. Có thể biên dịch lại bản học sinh bằng cùng lệnh với `main.tex`. Giữ tên `build/main.pdf` và `build/giao-vien.pdf` riêng biệt.
- Đọc cả hai PDF đã biên dịch. Kiểm tra tiếng Việt, công thức, hình, bảng, số trang, ngắt trang, điểm và thứ tự câu. Xác nhận bản học sinh chỉ chứa nội dung phát đề, không chứa phụ lục hoặc dấu hiệu tiết lộ đáp án. Khi gửi học sinh, chỉ gửi PDF học sinh vì dự án và tệp nguồn chứa cả tài liệu giáo viên.
- Báo kết quả rà theo mã câu, phát hiện và cách đã sửa hoặc đề xuất sửa. Nêu cụ thể điều gì chưa kiểm tra được và nội dung cần giáo viên xác nhận trước khi dùng đề chính thức.
