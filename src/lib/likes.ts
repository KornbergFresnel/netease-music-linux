import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { tauri } from "../api/tauri";
import { useAuthStore } from "../stores/auth";
import { toast } from "../stores/toast";
import { errorText } from "./format";

/** 当前用户红心歌曲 ID 列表（未登录时不请求） */
export function useLikedIds() {
  const loggedIn = Boolean(useAuthStore((s) => s.session?.logged_in));
  return useQuery({
    queryKey: ["likedIds"],
    queryFn: () => tauri.ncmLikedIds(),
    enabled: loggedIn,
    staleTime: 5 * 60_000,
  });
}

/** 红心 / 取消红心（乐观更新 + 错误回滚 + 失效相关歌单缓存） */
export function useLikeSong() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ trackId, like }: { trackId: number; like: boolean }) =>
      tauri.ncmLikeSong(trackId, like),
    onMutate: async ({ trackId, like }) => {
      await queryClient.cancelQueries({ queryKey: ["likedIds"] });
      const previous = queryClient.getQueryData<number[]>(["likedIds"]);
      if (previous) {
        queryClient.setQueryData<number[]>(
          ["likedIds"],
          like
            ? previous.includes(trackId)
              ? previous
              : [...previous, trackId]
            : previous.filter((id) => id !== trackId),
        );
      }
      return { previous };
    },
    onError: (err, _vars, ctx) => {
      if (ctx?.previous) queryClient.setQueryData(["likedIds"], ctx.previous);
      toast(`红心操作失败：${errorText(err)}`, "error");
    },
    onSuccess: (_data, vars) => {
      toast(vars.like ? "已添加到我喜欢的音乐" : "已取消红心", "success");
      void queryClient.invalidateQueries({ queryKey: ["likedIds"] });
      void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
      void queryClient.invalidateQueries({ queryKey: ["playlist"] });
    },
  });
}
